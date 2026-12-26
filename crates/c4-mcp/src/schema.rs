//! A small builder for the JSON Schema of a tool's arguments.

use serde_json::{json, Map, Value};

/// One parameter of a tool.
#[derive(Debug, Clone, PartialEq)]
pub struct P {
    /// Argument name.
    pub name: &'static str,
    /// JSON Schema type.
    pub ty: &'static str,
    /// What it means.
    pub desc: &'static str,
    /// True when the call fails without it.
    pub required: bool,
    /// Value used when it is left out.
    pub default: Option<Value>,
    /// Item type when `ty` is `array`.
    pub items: Option<&'static str>,
    /// The allowed values, when there are only a few.
    pub one_of: Option<&'static [&'static str]>,
}

fn p(name: &'static str, ty: &'static str, desc: &'static str) -> P {
    P {
        name,
        ty,
        desc,
        required: false,
        default: None,
        items: None,
        one_of: None,
    }
}

/// A whole number.
pub fn int(name: &'static str, desc: &'static str) -> P {
    p(name, "integer", desc)
}

/// A number.
pub fn num(name: &'static str, desc: &'static str) -> P {
    p(name, "number", desc)
}

/// Text.
pub fn str_(name: &'static str, desc: &'static str) -> P {
    p(name, "string", desc)
}

/// Yes or no.
pub fn bool_(name: &'static str, desc: &'static str) -> P {
    p(name, "boolean", desc)
}

/// A list of whole numbers.
pub fn int_list(name: &'static str, desc: &'static str) -> P {
    P {
        items: Some("integer"),
        ..p(name, "array", desc)
    }
}

/// A JSON object of any shape.
pub fn object_(name: &'static str, desc: &'static str) -> P {
    p(name, "object", desc)
}

impl P {
    /// The call fails without it.
    pub fn req(mut self) -> P {
        self.required = true;
        self
    }

    /// The value used when it is left out.
    pub fn default(mut self, v: impl Into<Value>) -> P {
        self.default = Some(v.into());
        self
    }

    /// Only these values are allowed.
    pub fn one_of(mut self, values: &'static [&'static str]) -> P {
        self.one_of = Some(values);
        self
    }
}

/// `{ "type": "object", "properties": ..., "required": [...] }`.
pub fn object(params: &[P]) -> Value {
    let mut props = Map::new();
    let mut required = Vec::new();
    for p in params {
        let mut s = Map::new();
        s.insert("type".into(), json!(p.ty));
        s.insert("description".into(), json!(p.desc));
        if let Some(d) = &p.default {
            s.insert("default".into(), d.clone());
        }
        if let Some(i) = p.items {
            s.insert("items".into(), json!({ "type": i }));
        }
        if let Some(e) = p.one_of {
            s.insert("enum".into(), json!(e));
        }
        props.insert(p.name.into(), Value::Object(s));
        if p.required {
            required.push(p.name);
        }
    }
    let mut out = Map::new();
    out.insert("type".into(), json!("object"));
    out.insert("properties".into(), Value::Object(props));
    if !required.is_empty() {
        out.insert("required".into(), json!(required));
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_schema() {
        let s = object(&[
            int("id", "Item id").req(),
            str_("format", "How to answer").default("json").one_of(&["json", "xml"]),
            int_list("ids", "Several ids"),
        ]);
        assert_eq!(s["type"], "object");
        assert_eq!(s["required"], json!(["id"]));
        assert_eq!(s["properties"]["format"]["enum"], json!(["json", "xml"]));
        assert_eq!(s["properties"]["format"]["default"], "json");
        assert_eq!(s["properties"]["ids"]["items"]["type"], "integer");
        assert!(object(&[]).get("required").is_none());
    }
}
