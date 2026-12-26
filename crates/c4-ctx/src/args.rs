//! Typed access to the JSON body of an op, with error messages that name the argument.

use crate::error::{AreaError, AreaResult};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// The JSON body of a call. A missing body is treated as `{}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Args {
    v: Value,
}

fn as_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|i| i != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

impl Args {
    /// Wrap a body. `null` becomes `{}`.
    pub fn new(v: Value) -> Args {
        Args {
            v: if v.is_null() { Value::Object(Default::default()) } else { v },
        }
    }

    /// The whole body.
    pub fn raw(&self) -> &Value {
        &self.v
    }

    /// One argument, if present and not `null`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.v.get(key).filter(|v| !v.is_null())
    }

    /// True when the argument is present and not `null`.
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    fn need(&self, key: &str) -> AreaResult<&Value> {
        self.get(key)
            .ok_or_else(|| AreaError::bad_request(format!("missing argument '{key}'")))
    }

    /// A required argument of any shape.
    pub fn value(&self, key: &str) -> AreaResult<&Value> {
        self.need(key)
    }

    /// A required whole number (a JSON number or a string of digits).
    pub fn i64(&self, key: &str) -> AreaResult<i64> {
        as_i64(self.need(key)?).ok_or_else(|| AreaError::bad_request(format!("argument '{key}' must be a whole number")))
    }

    /// An optional whole number.
    pub fn opt_i64(&self, key: &str) -> AreaResult<Option<i64>> {
        match self.get(key) {
            None => Ok(None),
            Some(_) => self.i64(key).map(Some),
        }
    }

    /// A whole number with a default.
    pub fn i64_or(&self, key: &str, default: i64) -> AreaResult<i64> {
        Ok(self.opt_i64(key)?.unwrap_or(default))
    }

    /// A required number.
    pub fn f64(&self, key: &str) -> AreaResult<f64> {
        let v = self.need(key)?;
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            .ok_or_else(|| AreaError::bad_request(format!("argument '{key}' must be a number")))
    }

    /// A required string.
    pub fn str(&self, key: &str) -> AreaResult<&str> {
        self.need(key)?
            .as_str()
            .ok_or_else(|| AreaError::bad_request(format!("argument '{key}' must be text")))
    }

    /// An optional string.
    pub fn opt_str(&self, key: &str) -> AreaResult<Option<&str>> {
        match self.get(key) {
            None => Ok(None),
            Some(_) => self.str(key).map(Some),
        }
    }

    /// A string with a default.
    pub fn str_or<'a>(&'a self, key: &str, default: &'a str) -> AreaResult<&'a str> {
        Ok(self.opt_str(key)?.unwrap_or(default))
    }

    /// A required yes/no (`true`, `1`, `"true"`, `"yes"`, ...).
    pub fn bool(&self, key: &str) -> AreaResult<bool> {
        as_bool(self.need(key)?).ok_or_else(|| AreaError::bad_request(format!("argument '{key}' must be true or false")))
    }

    /// An optional yes/no.
    pub fn opt_bool(&self, key: &str) -> AreaResult<Option<bool>> {
        match self.get(key) {
            None => Ok(None),
            Some(_) => self.bool(key).map(Some),
        }
    }

    /// A yes/no with a default.
    pub fn bool_or(&self, key: &str, default: bool) -> AreaResult<bool> {
        Ok(self.opt_bool(key)?.unwrap_or(default))
    }

    /// A required list of whole numbers.
    pub fn list_i64(&self, key: &str) -> AreaResult<Vec<i64>> {
        let bad = || AreaError::bad_request(format!("argument '{key}' must be a list of whole numbers"));
        self.need(key)?
            .as_array()
            .ok_or_else(bad)?
            .iter()
            .map(|v| as_i64(v).ok_or_else(bad))
            .collect()
    }

    /// The whole body as your own `Deserialize` struct.
    pub fn parse<T: DeserializeOwned>(&self) -> AreaResult<T> {
        serde_json::from_value(self.v.clone()).map_err(|e| AreaError::bad_request(format!("bad arguments: {e}")))
    }

    /// One argument as your own `Deserialize` type.
    pub fn parse_key<T: DeserializeOwned>(&self, key: &str) -> AreaResult<T> {
        serde_json::from_value(self.need(key)?.clone())
            .map_err(|e| AreaError::bad_request(format!("bad argument '{key}': {e}")))
    }
}

impl From<Value> for Args {
    fn from(v: Value) -> Args {
        Args::new(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_and_strings() {
        let a = Args::new(json!({ "id": 12, "sid": "34", "name": "Room", "on": "yes", "ids": [1, "2"], "n": null }));
        assert_eq!(a.i64("id").unwrap(), 12);
        assert_eq!(a.i64("sid").unwrap(), 34);
        assert_eq!(a.str("name").unwrap(), "Room");
        assert!(a.bool("on").unwrap());
        assert_eq!(a.list_i64("ids").unwrap(), vec![1, 2]);
        assert_eq!(a.opt_i64("n").unwrap(), None);
        assert_eq!(a.i64_or("missing", 7).unwrap(), 7);
        assert_eq!(a.i64("name").unwrap_err().code, "bad_request");
        assert!(a.i64("missing").unwrap_err().message.contains("missing argument 'missing'"));
    }

    #[test]
    fn null_body_is_empty_object() {
        let a = Args::new(Value::Null);
        assert!(!a.has("x"));
        assert_eq!(a.bool_or("x", true).unwrap(), true);
    }
}
