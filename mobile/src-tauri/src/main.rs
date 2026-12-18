// Desktop entry, for trying the phone UI on a computer. Phones start from `run` through the mobile entry point.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    breakpoint_mobile_lib::run()
}
