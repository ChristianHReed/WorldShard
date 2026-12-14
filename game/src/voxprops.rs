//! Trees, bushes, boulders, buildings and the farm's things drawn as voxel builds (stage 3 of the terrain editor
//! plan, first pass, 2026-12-14; the builds themselves are `worldshard::voxbuild`).
//!
//! Each thing in a near cell is one entity drawing its model's build: 80 cm cubes when it is first put down (the
//! cheapest to make), then finer as the player comes near (40 cm within 60 m, 20 cm within 25 m, 10 cm within
//! 10 m; big houses and old trees from 20 cm), a few milliseconds of building a frame, nearest first. The builds
//! are kept by model, cube size and tint and shared by every copy. Breaking works as before: a broken thing's
//! entity hides and its pieces fly. The thin plants stay single stalks. `?voxprops=0` (or `?vox=0`) draws the
//! smooth models instead.

use std::collections::HashMap;

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;

use worldshard::meshgen::Tint;
use worldshard::models::ModelData;
use worldshard::voxbuild;

use crate::{now_ms, switched_off, to_mesh, Quality};

/// A thing drawn as a build: which model, its tint, and the cube size it is drawn with now.
#[derive(Component)]
pub struct VoxProp {
    pub model: u16,
    pub tint: Tint,
    pub lod: u8,
}

#[derive(Resource, Default)]
pub struct VoxProps {
    meshes: HashMap<(u16, u8, Tint), (Handle<Mesh>, Aabb)>,
    mat: Option<Handle<StandardMaterial>>,
    on: Option<bool>,
}

impl VoxProps {
    /// Are things drawn as builds?
    pub fn on(&mut self, q: &Quality) -> bool {
        *self.on.get_or_insert_with(|| q.vox.is_some() && !switched_off("vox") && !switched_off("voxprops"))
    }

    /// The material every build draws with (their colours are in the cubes).
    pub fn material(&mut self, materials: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
        self.mat
            .get_or_insert_with(|| materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.88, reflectance: 0.2, ..default() }))
            .clone()
    }

    /// A model's build at a cube size, made the first time it is asked for.
    pub fn mesh(&mut self, meshes: &mut Assets<Mesh>, data: &ModelData, model: u16, lod: u8, tint: Tint) -> (Handle<Mesh>, Aabb) {
        let lod = lod.max(voxbuild::min_lod(data));
        self.meshes
            .entry((model, lod, tint))
            .or_insert_with(|| {
                let (mesh, aabb) = to_mesh(voxbuild::build_mesh(data, lod, tint));
                (meshes.add(mesh), aabb)
            })
            .clone()
    }

    fn ready(&self, model: u16, lod: u8, tint: Tint, data: &ModelData) -> bool {
        self.meshes.contains_key(&(model, lod.max(voxbuild::min_lod(data)), tint))
    }
}

/// Each build drawn at the cube size its distance calls for (a metre of give either way so it doesn't flicker),
/// nearest first, a few milliseconds of making builds a frame.
pub fn voxprop_lod(
    mut meshes: ResMut<Assets<Mesh>>,
    mut vp: ResMut<VoxProps>,
    ma: Res<crate::ModelAssets>,
    cam: Query<&GlobalTransform, With<Camera3d>>,
    mut props: Query<(&mut VoxProp, &GlobalTransform, &mut Mesh3d, &mut Aabb)>,
) {
    let Ok(cam) = cam.single() else { return };
    let eye = cam.translation();
    let t0 = now_ms();
    // what needs changing, nearest first
    let mut list: Vec<(f32, u8, u16, Tint, Mut<VoxProp>, Mut<Mesh3d>, Mut<Aabb>)> = Vec::new();
    for (p, gt, m, a) in props.iter_mut() {
        let d = gt.translation().distance(eye) as f64;
        let lod = voxbuild::lod_for(d);
        let coarser_ok = lod > p.lod && voxbuild::lod_for((d - 1.0).max(0.0)) > p.lod;
        if lod < p.lod || coarser_ok {
            let (model, tint) = (p.model, p.tint);
            list.push((d as f32, lod, model, tint, p, m, a));
        }
    }
    if list.is_empty() {
        return;
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, lod, model, tint, mut p, mut m, mut a) in list {
        let Some(data) = ma.data.get(model as usize).and_then(|d| d.clone()) else { continue };
        if !vp.ready(model, lod, tint, &data) && now_ms() - t0 > 6.0 {
            continue;
        }
        let (h, aabb) = vp.mesh(&mut meshes, &data, model, lod, tint);
        m.0 = h;
        *a = aabb;
        p.lod = lod;
    }
}
