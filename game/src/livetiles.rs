//! Edited tiles from the repo (`data/tiles/`, written by the editor's Save and replace on main): the page fetches
//! those round the player (game/web/index.html) and hands them over in `window.wsTilesQueue`; they are put in
//! place here, so the live game shows a replaced tile within minutes, with no new build.

use std::collections::HashMap;

use bevy::prelude::*;
use worldshard::sculpt::tile_of_file;
use worldshard::voxground;

use crate::breaking::Breakage;
use crate::{page_set_text, page_take_bytes, Player};

#[derive(Resource, Default)]
pub struct LiveTiles {
    near: Option<(i64, i64)>,
    /// each tile as it is on main (the editor's Discard goes back to these)
    pub main: HashMap<(i64, i64), Vec<u8>>,
}

pub fn live_tiles(pl: Res<Player>, mut bk: ResMut<Breakage>, mut lt: ResMut<LiveTiles>) {
    // the 5 × 5 tiles round the player (the voxel ground is the 3 × 3)
    let here = voxground::tile_of(pl.x, pl.z);
    if lt.near != Some(here) {
        lt.near = Some(here);
        let mut want = Vec::with_capacity(25);
        for dz in -2..=2 {
            for dx in -2..=2 {
                want.push(format!("{},{}", here.0 + dx, here.1 + dz));
            }
        }
        page_set_text("wsTilesWant", &want.join(";"));
    }
    for _ in 0..2 {
        let Some(bytes) = page_take_bytes("wsTilesQueue") else { break };
        let Some(tile) = tile_of_file(&bytes) else { continue };
        // (a tile already edited here, by the editor's draft or brushes, keeps those edits)
        if !bk.ground.edits.has_tile(tile) && bk.ground.edits.from_bytes(&bytes).is_err() {
            continue;
        }
        lt.main.insert(tile, bytes);
    }
}
