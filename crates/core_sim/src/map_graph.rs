use crate::Fixed64;
use serde::{Deserialize, Serialize};

pub type ProvinceId = u32;

/// Compressed Sparse Row (CSR) adjacency graph for provinces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CsrGraph {
    pub offsets: Vec<u32>,
    pub neighbors: Vec<ProvinceId>,
    pub edge_cost: Vec<Fixed64>,
    pub edge_flags: Vec<u32>,
}

impl CsrGraph {
    pub fn province_count(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    pub fn neighbors_of(&self, id: ProvinceId) -> &[ProvinceId] {
        let idx = id as usize;
        if idx + 1 >= self.offsets.len() {
            return &[];
        }
        let start = self.offsets[idx] as usize;
        let end = self.offsets[idx + 1] as usize;
        &self.neighbors[start..end]
    }

    /// Generates a deterministic 4-connected grid of `width * height` provinces
    /// with neighbors strictly sorted by `ProvinceId`.
    pub fn generate_grid(width: u32, height: u32) -> Self {
        let total = (width as usize).saturating_mul(height as usize);
        let mut offsets = Vec::with_capacity(total + 1);
        let mut neighbors = Vec::with_capacity(total * 4);
        let mut edge_cost = Vec::with_capacity(total * 4);
        let mut edge_flags = Vec::with_capacity(total * 4);

        offsets.push(0);
        for y in 0..height {
            for x in 0..width {
                let mut local = [u32::MAX; 4];
                let mut count = 0usize;
                if y > 0 {
                    local[count] = (y - 1) * width + x;
                    count += 1;
                }
                if x > 0 {
                    local[count] = y * width + (x - 1);
                    count += 1;
                }
                if x + 1 < width {
                    local[count] = y * width + (x + 1);
                    count += 1;
                }
                if y + 1 < height {
                    local[count] = (y + 1) * width + x;
                    count += 1;
                }
                local[..count].sort_unstable();
                for &n in &local[..count] {
                    neighbors.push(n);
                    edge_cost.push(Fixed64::ONE);
                    edge_flags.push(0);
                }
                offsets.push(neighbors.len() as u32);
            }
        }

        Self {
            offsets,
            neighbors,
            edge_cost,
            edge_flags,
        }
    }

    /// Builds an undirected CSR graph from dense 0-based edges `(a, b, cost, flags)`.
    /// Self-loops and out-of-range node indices are ignored; duplicate edges are merged
    /// deterministically, and each node's neighbor list is sorted by ascending `ProvinceId`.
    pub fn from_edges(node_count: usize, edges: &[(ProvinceId, ProvinceId, Fixed64, u32)]) -> Self {
        let mut adj: Vec<Vec<(ProvinceId, Fixed64, u32)>> = vec![Vec::new(); node_count];
        for &(a, b, cost, flags) in edges {
            let ai = a as usize;
            let bi = b as usize;
            if ai >= node_count || bi >= node_count || ai == bi {
                continue;
            }
            adj[ai].push((b, cost, flags));
            adj[bi].push((a, cost, flags));
        }

        let mut offsets = Vec::with_capacity(node_count + 1);
        let mut total_edges = 0usize;
        for list in &mut adj {
            list.sort_unstable_by_key(|e| e.0);
            list.dedup_by_key(|e| e.0);
            total_edges = total_edges.saturating_add(list.len());
        }

        let mut neighbors = Vec::with_capacity(total_edges);
        let mut edge_cost = Vec::with_capacity(total_edges);
        let mut edge_flags = Vec::with_capacity(total_edges);

        offsets.push(0);
        for list in adj {
            for (nbr, cost, flags) in list {
                neighbors.push(nbr);
                edge_cost.push(cost);
                edge_flags.push(flags);
            }
            offsets.push(neighbors.len() as u32);
        }

        Self {
            offsets,
            neighbors,
            edge_cost,
            edge_flags,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_100x100_sorted_neighbors() {
        let g = CsrGraph::generate_grid(100, 100);
        assert_eq!(g.province_count(), 10_000);
        for p in 0..10_000u32 {
            let n = g.neighbors_of(p);
            assert!(n.windows(2).all(|w| w[0] < w[1]));
        }
    }
}
