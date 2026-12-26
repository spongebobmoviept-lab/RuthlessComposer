//! The area registry: which area crates are compiled in, and the dispatch to them.

use c4_ctx::{AreaError, AreaResult, Ctx, OpInfo, Value};
use serde::Serialize;

/// Every area key of the product, compiled in or not.
pub const ALL_KEYS: &[&str] = &[
    "system",
    "connections",
    "media",
    "agents",
    "programming",
    "tools",
    "drivers",
    "navigator",
];

/// One compiled-in area.
#[derive(Debug, Clone, Serialize)]
pub struct AreaInfo {
    /// The area key.
    pub key: &'static str,
    /// Its ops.
    pub ops: &'static [OpInfo],
}

macro_rules! areas {
    ($( $feature:literal => $krate:ident ),* $(,)?) => {
        /// The areas this binary was built with.
        pub fn enabled() -> Vec<AreaInfo> {
            #[allow(unused_mut)]
            let mut out = Vec::new();
            $(
                #[cfg(feature = $feature)]
                out.push(AreaInfo { key: $krate::KEY, ops: $krate::OPS });
            )*
            out
        }

        /// Run `op` of `area`.
        pub async fn dispatch(area: &str, op: &str, args: Value, ctx: &Ctx) -> AreaResult {
            $(
                #[cfg(feature = $feature)]
                if area == $krate::KEY {
                    return $krate::dispatch(op, args, ctx).await;
                }
            )*
            let _ = (op, args, ctx);
            if ALL_KEYS.contains(&area) {
                Err(AreaError::new(
                    404,
                    "area_disabled",
                    format!("This c4d was built without the area '{area}' (cargo feature area-{area})."),
                ))
            } else {
                Err(AreaError::new(404, "unknown_area", format!("There is no area '{area}'.")))
            }
        }
    };
}

areas! {
    "area-system" => c4_area_system,
    "area-connections" => c4_area_connections,
    "area-media" => c4_area_media,
    "area-agents" => c4_area_agents,
    "area-programming" => c4_area_programming,
    "area-tools" => c4_area_tools,
    "area-drivers" => c4_area_drivers,
    "area-navigator" => c4_area_navigator,
}

/// The `OpInfo` of one op, if the area lists it.
pub fn op_info(area: &str, op: &str) -> Option<OpInfo> {
    enabled()
        .into_iter()
        .find(|a| a.key == area)
        .and_then(|a| a.ops.iter().find(|o| o.name == op).copied())
}
