//! the games the remaster toolkit (qol) knows, each its own file; a game w/o one plays as it always did

pub mod star_map;
pub mod sticker_star;

use crate::qol::remaster::Profile;

pub fn profile(program_id: u64) -> Option<&'static Profile> {
    [&sticker_star::PROFILE].into_iter().find(|profile| profile.program_id == program_id)
}
