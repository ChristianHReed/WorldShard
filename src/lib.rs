//! WorldShard game library.
//!
//! `worldgen` is engine-independent: it builds the island (shape, heights,
//! region colours, lava, lakes) from the same seed and recipe as the
//! design map, so every build of the game produces the same world.
pub mod breakage;
pub mod fluid;
pub mod lod;
pub mod maptiles;
pub mod bridge;
pub mod city;
pub mod landmarks;
pub mod meshgen;
pub mod models;
pub mod places;
pub mod save;
pub mod sculpt;
pub mod tiles;
pub mod sky;
pub mod voxel;
pub mod voxbuild;
pub mod voxground;
pub mod workbench;
pub mod world;
pub mod worldgen;
