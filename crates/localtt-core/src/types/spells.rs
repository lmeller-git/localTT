//! The area of a spell.

use serde::{Deserialize, Serialize};

/// The area that a spell covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SpellArea {
    /// Its shape.
    pub shape: AreaShape,
    /// Its size in feet: the radius where there is one, else the length.
    pub feet: u16,
}

/// The shape of an area.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AreaShape {
    /// Cone.
    Cone,
    /// Cube.
    Cube,
    /// Cylinder.
    Cylinder,
    /// Line.
    Line,
    /// Sphere.
    Sphere,
    /// A square on the ground.
    Square,
    /// Everything within a distance, where the text names no body.
    Circle,
}
