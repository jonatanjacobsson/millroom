//! Tool clearance: does any part of the tool assembly touch, or come closer than a margin to,
//! the material left in the stock or a protected body, along a program in order?
//! A clear result is a calculation on stated geometry. It never authorizes machining.

mod body;
mod grid;
mod part;
mod request;
mod world;

pub use request::{build, clearance, moves, Built};
pub use world::{Move, Options, Pose, Report, Tool, World};

#[cfg(test)]
mod tests;
