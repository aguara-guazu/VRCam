//! Where a phone is in a room, from its camera and its motion sensors.
//!
//! The world has Z up. The body of the phone is the one of its motion sensors.

pub mod bundle;
pub mod camera;
pub mod dense;
pub mod desk;
pub mod engine;
pub mod filter;
pub mod geometry;
pub mod hands;
pub mod image;
#[cfg(feature = "android")]
mod jni;
mod lanes;
pub mod live;
pub mod map;
pub mod mapper;
pub mod motion;
pub mod patch;
pub mod place;
pub mod store;
pub mod tape;
#[cfg(any(test, feature = "bench"))]
pub mod sim;
pub mod track;
