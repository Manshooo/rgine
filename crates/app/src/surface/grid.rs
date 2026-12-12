use engine_core::glam::DVec3;
use std::collections::HashMap;
use std::f64::consts::TAU;

pub(super) struct Site {
    pub direction: DVec3,
    pub patch: u8,
    adjacent: [u32; 6],
    degree: usize,
}

impl Site {
    pub fn neighbors(&self) -> &[u32] {
        &self.adjacent[..self.degree]
    }

    fn connect(&mut self, other: u32) {
        if !self.neighbors().contains(&other) {
            self.adjacent[self.degree] = other;
            self.degree += 1;
        }
    }
}

// Two staggered pentagons put the equator exactly on grid edges for even n.
// Seed changes the prime meridian without changing the numbering convention.
pub(super) fn generate(seed: u64, n: usize) -> Vec<Site> {
    let phase = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) as f64 / (u64::MAX as f64) * TAU;
    // Keep the belt at integer heights until after subdivision. Opposite
    // barycentric contributions then cancel exactly along the equator.
    let pole = DVec3::Y * 5f64.sqrt();
    let mut vertices = vec![pole, -pole];
    for i in 0..10 {
        let (z, x) = (phase + i as f64 * TAU / 10.).sin_cos();
        let y = if i % 2 == 0 { 1. } else { -1. };
        vertices.push(DVec3::new(2. * x, y, 2. * z));
    }

    let mut sites = Vec::with_capacity(10 * n * n + 2);
    let mut boundary = HashMap::new();
    for face in 0..20u8 {
        let i = (face % 10) as usize;
        let a = 2 + i;
        let b = 2 + (i + 2) % 10;
        let c = if face < 10 { 2 + (i + 1) % 10 } else { i % 2 };
        let mut previous = Vec::new();
        for j in 0..=n {
            let mut row = Vec::with_capacity(n + 1 - j);
            for k in 0..=n - j {
                let l = n - j - k;
                let mut insert = || {
                    let point =
                        vertices[a] * j as f64 + vertices[b] * k as f64 + vertices[c] * l as f64;
                    let index = sites.len() as u32;
                    sites.push(Site {
                        direction: point.normalize(),
                        patch: face,
                        adjacent: [0; 6],
                        degree: 0,
                    });
                    index
                };
                // Weld seams by exact integer barycentric weights, including
                // the five copies of each icosahedron corner.
                let id = if j * k * l == 0 {
                    let mut key = [(j, a), (k, b), (l, c)];
                    key.sort_unstable();
                    for (weight, vertex) in &mut key {
                        if *weight == 0 {
                            *vertex = 0;
                        }
                    }
                    *boundary.entry(key).or_insert_with(insert)
                } else {
                    insert()
                };
                let mut link = |other: u32| {
                    sites[id as usize].connect(other);
                    sites[other as usize].connect(id);
                };
                if k > 0 {
                    link(row[k - 1]);
                }
                if j > 0 {
                    link(previous[k]);
                    link(previous[k + 1]);
                }
                row.push(id);
            }
            previous = row;
        }
    }

    // Cyclic order for polygon construction and game-defined footprints.
    for index in 0..sites.len() {
        let site = &sites[index];
        let normal = site.direction;
        let x = normal.any_orthonormal_vector();
        let y = normal.cross(x);
        let mut ring = site.adjacent;
        let mut angles = [(0., 0); 6];
        for (i, &adjacent) in site.neighbors().iter().enumerate() {
            let p = sites[adjacent as usize].direction;
            angles[i] = (p.dot(y).atan2(p.dot(x)), adjacent);
        }
        angles[..site.degree].sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (slot, (_, id)) in ring.iter_mut().zip(angles) {
            *slot = id;
        }
        // Fix the starting neighbor independently of the tangent basis.
        let ordered = &mut ring[..site.degree];
        let first = ordered
            .iter()
            .enumerate()
            .min_by_key(|(_, id)| **id)
            .unwrap()
            .0;
        ordered.rotate_left(first);
        sites[index].adjacent = ring;
    }
    sites
}
