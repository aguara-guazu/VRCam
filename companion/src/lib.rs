//! Nitro Cam Companion: the app that goes with the camera prop for VRChat.
//!
//! It saves the prop's photos as DNG with depth, exposure data and the world
//! where they were taken, and buzzes the controller on focus and on shutter.
//! It only uses permitted paths: OSC, window capture with the Windows API,
//! reading VRChat's log and OpenVR.
//!
//! There are two executables on top of this same code. `vrcam-companion`
//! (window, tray icon and SteamVR tab; see `gui`) is the one delivered to
//! whoever uses the prop. `vrcam-companion-cli` (console commands; see `cli`)
//! is a development tool, for diagnostics and tests.

pub mod app;
pub mod autostart;
pub mod capture;
pub mod channel;
pub mod cli;
pub mod config;
pub mod demo;
pub mod dng;
pub mod dns;
pub mod feed;
pub mod gui;
pub mod i18n;
pub mod nominal;
pub mod osc;
pub mod oscquery;
pub mod output;
pub mod phone;
pub mod protocol;
pub mod selftest;
pub mod sensor;
pub mod status;
pub mod ui;
pub mod update;
pub mod vr;
pub mod vrclog;
pub mod wintime;
