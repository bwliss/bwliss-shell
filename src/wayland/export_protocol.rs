// SPDX-License-Identifier: LicenseRef-Unknown
//! Client bindings for KitWM's `hyprland_toplevel_export_v1` protocol.

#[allow(
    dead_code,
    non_camel_case_types,
    unused_imports,
    unused_variables,
    unused_unsafe,
    non_upper_case_globals,
    non_snake_case,
    clippy::all
)]
pub mod export_gen {
    use wayland_client;
    use wayland_client::protocol::*;
    use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        use wayland_protocols_wlr::foreign_toplevel::v1::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/hyprland-toplevel-export-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/hyprland-toplevel-export-v1.xml");
}

#[allow(
    dead_code,
    non_camel_case_types,
    unused_imports,
    unused_variables,
    unused_unsafe,
    non_upper_case_globals,
    non_snake_case,
    clippy::all
)]
pub mod kit_export_gen {
    use wayland_client;
    use wayland_client::protocol::*;
    use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        use wayland_protocols_wlr::foreign_toplevel::v1::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/kit-window-export-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/kit-window-export-v1.xml");
}
