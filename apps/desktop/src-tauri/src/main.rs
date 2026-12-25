//! CADLearn desktop executable entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    cadl_desktop_lib::run();
}
