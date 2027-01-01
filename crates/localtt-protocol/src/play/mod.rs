//! From a sheet to a command: attacks, spells and the damage that somebody wrote.
//!
//! Pure: DTOs in, effects and commands out. The browser and an agent at the table
//! turn the same line into the same effect with it.

mod attack;
mod cast;
mod damage;

pub use attack::{propose, weapon, written_attack};
pub use cast::{
    Payment,
    SpellEffect,
    asks_for_material,
    cast_command,
    effect,
    problems,
    spell,
    usual_payment,
};
pub use damage::{bonus_dice, damage_of, with_bonus, written_amounts, written_damage};
