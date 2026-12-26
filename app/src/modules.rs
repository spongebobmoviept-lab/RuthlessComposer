//! The parts of the program, one per owner. Each stands behind its own feature.
use area::Module;

pub fn modules() -> Vec<Module> {
    vec![
        #[cfg(feature = "ui-system")] ui_system::module(),
        #[cfg(feature = "ui-connections")] ui_connections::module(),
        #[cfg(feature = "ui-media")] ui_media::module(),
        #[cfg(feature = "ui-agents")] ui_agents::module(),
        #[cfg(feature = "ui-script")] ui_script::module(),
        #[cfg(feature = "ui-actions")] ui_actions::module(),
        #[cfg(feature = "ui-tools")] ui_tools::module(),
        #[cfg(feature = "ui-drivers")] ui_drivers::module(),
        #[cfg(feature = "ui-docs")] ui_docs::module(),
        #[cfg(feature = "ui-plan")] ui_plan::module(),
        #[cfg(feature = "ui-shell")] ui_shell::module(),
        #[cfg(feature = "field")] field::module(),
        #[cfg(feature = "ui-net")] ui_net::module(),
    ]
}
