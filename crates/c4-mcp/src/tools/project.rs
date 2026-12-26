//! Project identity and settings, and saving the project.

use super::{director, scalar, tool, write_reply, Proof};
use crate::schema::str_;
use crate::{Out, Server, Tool, ToolResult};
use c4_ctx::c4_core::{Director, Response};
use c4_ctx::{json, AreaError, AreaResult, Args};

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool!(
            "project_info",
            "project",
            Read,
            "Project settings",
            "Project identity and settings in one call: project version, lock state, locale, country, time zone, latitude, longitude, zip code, date, time, SSL-only. (Date and time come from the controller's System Manager and are empty on a virtual controller.)",
            [],
            project_info
        ),
        tool!(
            "set_project_setting",
            "project",
            Write,
            "Change a project setting",
            "Change one project setting, then read it back. setting: latitude | longitude | timezone (an Olson name such as the one project_info shows) | country (value = code like US, value2 = full name) | locale (value = locale, value2 = secondary locale, value3 = encoding) | zipcode | ssl_only (value = true/false). An empty value is stored as empty, so always pass the full value. Checked on the lab: timezone by a real change, locale by its change event, the rest only by setting the value they already had (zipcode not provable there).",
            [
                str_("setting", "Which setting")
                    .req()
                    .one_of(&["latitude", "longitude", "timezone", "country", "locale", "zipcode", "ssl_only"]),
                str_("value", "The new value").req(),
                str_("value2", "Second part (country name, secondary locale)").default(""),
                str_("value3", "Third part (locale encoding)").default(""),
            ],
            set_project_setting
        )
        .idempotent(),
        tool!(
            "save_project",
            "project",
            Write,
            "Save the project",
            "Persist all pending edits to the controller's project. Call this after the write tools; otherwise the edits are lost on the next project load. There is nothing to read back, so the answer is never 'verified'.",
            [],
            save_project
        )
        .idempotent()
        .untested(),
    ]
}

async fn project_info(s: &Server, _a: &Args) -> ToolResult {
    let d = director(s).await?;
    Ok(Out::Json(json!({
        "project_version": scalar(d.get_project_version().await?)?,
        "locked": scalar(d.is_project_locked().await?)?,
        "locale": scalar(d.get_locale().await?)?,
        "country": scalar(d.get_country().await?)?,
        "timezone": scalar(d.get_timezone().await?)?,
        "latitude": scalar(d.get_latitude().await?)?,
        "longitude": scalar(d.get_longitude().await?)?,
        "zipcode": scalar(d.get_zipcode().await?)?,
        "date": scalar(d.get_date().await?)?,
        "time": scalar(d.get_time().await?)?,
        "ssl_only": scalar(d.get_ssl_only().await?)?,
    })))
}

async fn read_setting(d: &Director, setting: &str) -> AreaResult<String> {
    scalar(match setting {
        "latitude" => d.get_latitude().await?,
        "longitude" => d.get_longitude().await?,
        "timezone" => d.get_timezone().await?,
        "country" => d.get_country().await?,
        "locale" => d.get_locale().await?,
        "zipcode" => d.get_zipcode().await?,
        _ => d.get_ssl_only().await?,
    })
}

fn truthy(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

/// True when what reads back means the same as what was asked for.
fn same_setting(setting: &str, now: &str, wanted: &str) -> bool {
    match setting {
        "latitude" | "longitude" => match (now.trim().parse::<f64>(), wanted.trim().parse::<f64>()) {
            (Ok(a), Ok(b)) => (a - b).abs() < 1e-6,
            _ => now.trim() == wanted.trim(),
        },
        "ssl_only" => truthy(now).is_some() && truthy(now) == truthy(wanted),
        // The Director may answer the code, the name, or both.
        "country" | "locale" => now.trim() == wanted.trim() || now.contains(wanted.trim()),
        _ => now.trim() == wanted.trim(),
    }
}

async fn set_project_setting(s: &Server, a: &Args) -> ToolResult {
    let setting = a.str("setting")?.trim().to_ascii_lowercase();
    let (value, value2, value3) = (a.str("value")?, a.str_or("value2", "")?, a.str_or("value3", "")?);
    const KNOWN: [&str; 7] = ["latitude", "longitude", "timezone", "country", "locale", "zipcode", "ssl_only"];
    if !KNOWN.contains(&setting.as_str()) {
        return Err(AreaError::bad_request(format!(
            "unknown setting '{setting}'. Known: {}.",
            KNOWN.join(", ")
        )));
    }
    if setting != "zipcode" && value.trim().is_empty() {
        return Err(AreaError::bad_request(format!("Refusing to store an empty value for {setting}.")));
    }
    match setting.as_str() {
        "latitude" | "longitude" => {
            let limit = if setting == "latitude" { 90.0 } else { 180.0 };
            match value.trim().parse::<f64>() {
                Ok(v) if v.abs() <= limit => {}
                _ => return Err(AreaError::bad_request(format!("{setting} must be a number between -{limit} and {limit}."))),
            }
        }
        "country" if value2.trim().is_empty() => {
            return Err(AreaError::bad_request("country needs value = code and value2 = full name"));
        }
        "locale" if value2.trim().is_empty() || value3.trim().is_empty() => {
            return Err(AreaError::bad_request("locale needs value, value2 (secondary) and value3 (encoding)"));
        }
        "ssl_only" if truthy(value).is_none() => {
            return Err(AreaError::bad_request("ssl_only needs true or false"));
        }
        _ => {}
    }
    let d = director(s).await?;
    let before = read_setting(&d, &setting).await?;
    let r: Response = match setting.as_str() {
        "latitude" => d.set_latitude(value.trim()).await?,
        "longitude" => d.set_longitude(value.trim()).await?,
        "timezone" => d.set_timezone(value.trim()).await?,
        "country" => d.set_country(value.trim(), value2.trim()).await?,
        "locale" => d.set_locale(value.trim(), value2.trim(), value3.trim()).await?,
        "zipcode" => d.set_zipcode(value.trim()).await?,
        _ => d.set_ssl_only(truthy(value).unwrap_or(false)).await?,
    }
    .check()?;
    let now = read_setting(&d, &setting).await?;
    let proof = if same_setting(&setting, &now, value) {
        Proof::yes(format!("{setting} reads back as '{now}'."))
    } else if now == before {
        Proof::no(format!(
            "The Director accepted the call, but {setting} still reads '{now}', not '{value}'."
        ))
    } else {
        Proof::unknown(format!("{setting} changed and now reads '{now}' (asked for '{value}')."))
    };
    write_reply(&r, None, proof, json!({ "before": before, "now": now }))
}

async fn save_project(s: &Server, _a: &Args) -> ToolResult {
    let r = director(s).await?.save_project().await?.check()?;
    write_reply(
        &r,
        None,
        Proof::unknown("The Director accepted SaveProject. There is no call that reads back whether the project file was written."),
        json!({ "note": "Asked the controller to save the project." }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_compare_by_meaning() {
        assert!(same_setting("latitude", "40.5000", "40.5"));
        assert!(!same_setting("latitude", "40.5", "41"));
        assert!(same_setting("ssl_only", "1", "true"));
        assert!(same_setting("ssl_only", "False", "false"));
        assert!(!same_setting("ssl_only", "", "false"));
        assert!(same_setting("country", "US United States", "US"));
        assert!(same_setting("timezone", "Europe/Berlin", "Europe/Berlin"));
        assert!(!same_setting("timezone", "Europe/Berlin", "Europe/Paris"));
    }
}
