//! The area crates of the native program, as op sets for [`c4_ctx::Program`].
//!
//! Each area is behind its own cargo feature, so a broken area never blocks this crate, and a
//! program that brings its own sets ([`Server::for_program`](crate::Server::for_program)) builds
//! this crate with `default-features = false`.

use c4_ctx::OpSet;

/// The areas compiled into this build.
pub fn enabled() -> Vec<OpSet> {
    #[allow(unused_mut)]
    let mut out = Vec::new();
    macro_rules! areas {
        ($( $feature:literal => $krate:ident ),* $(,)?) => {
            $(
                #[cfg(feature = $feature)]
                out.push(c4_ctx::op_set!($krate));
            )*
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
        "area-find" => c4_area_find,
        "area-plan" => c4_area_plan,
        "area-docs" => c4_area_docs,
        "area-net" => c4_area_net,
        "area-ovrc" => c4_area_ovrc,
        "area-migrate" => c4_area_migrate,
        "area-lab" => c4_area_lab,
        "area-place" => c4_place,
        "area-ai" => c4_ai,
    }
    // An AI that cannot open a PDF gets its words.
    #[cfg(all(feature = "area-ai", feature = "area-docs"))]
    c4_ai::read_pdf_with(|b| c4_area_docs::pdf::load(b).map(|p| c4_area_docs::pdf::words(&p)));
    out
}
