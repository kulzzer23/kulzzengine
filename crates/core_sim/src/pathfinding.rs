use crate::*;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

pub(crate) type RouteKey = (CountryId, ProvinceId, Option<ProvinceId>, ProvinceId);
const CLUSTER: u32 = 32;

impl WorldState {
    /// Проверяет проходимость провинции для страны (не море, своя или вражеская).
    #[inline]
    pub(crate) fn passable(&self, c: CountryId, p: ProvinceId) -> bool {
        (p as usize) < self.graph.province_count()
            && !self.military.sea.contains(&p)
            && self
                .controller(p)
                .is_some_and(|o| o == c || self.military.at_war(c, o))
    }

    #[inline]
    fn is_hostile_fort(&self, c: CountryId, p: ProvinceId) -> bool {
        self.military
            .forts
            .get(&p)
            .is_some_and(|v| v.fort_level > 0)
            && self
                .controller(p)
                .is_some_and(|o| self.military.at_war(c, o))
    }

    /// Проверяет допустимость шага `p -> n` с учётом ZoC вражеских фортов.
    pub(crate) fn legal_step(
        &self,
        c: CountryId,
        prev: Option<ProvinceId>,
        p: ProvinceId,
        n: ProvinceId,
    ) -> bool {
        if !self.passable(c, n) || !self.graph.neighbors_of(p).contains(&n) {
            return false;
        }
        if prev == Some(n) {
            return true;
        }
        if self.is_hostile_fort(c, p) {
            return false;
        }
        let mut restricted = false;
        for &f in self.graph.neighbors_of(p) {
            if self.is_hostile_fort(c, f) {
                if f == n {
                    return true;
                }
                restricted = true;
            }
        }
        !restricted
    }

    /// Стоимость перехода по ребру графа (минимум `Fixed64(1)`).
    pub(crate) fn edge_cost(&self, p: ProvinceId, n: ProvinceId) -> Fixed64 {
        self.graph
            .neighbors_of(p)
            .iter()
            .position(|&i| i == n)
            .and_then(|i| {
                self.graph
                    .edge_cost
                    .get(self.graph.offsets[p as usize] as usize + i)
            })
            .copied()
            .unwrap_or(Fixed64::ONE)
            .max(Fixed64(1))
    }

    // Абстрактная эвристика HPA*: внутрикластерные переходы имеют нулевую оценку (допустимая нижняя граница).
    fn cluster_bounds(&self, target: ProvinceId) -> Vec<i128> {
        let count = self.graph.province_count().div_ceil(CLUSTER as usize);
        if count < 3 {
            return vec![0; count];
        }
        let mut edges = vec![BTreeMap::<usize, i128>::new(); count];
        for p in 0..self.graph.province_count() as u32 {
            let a = (p / CLUSTER) as usize;
            for &n in self.graph.neighbors_of(p) {
                let b = (n / CLUSTER) as usize;
                if a != b {
                    let cost = i128::from(self.edge_cost(p, n).raw());
                    edges[b]
                        .entry(a)
                        .and_modify(|v| *v = (*v).min(cost))
                        .or_insert(cost);
                }
            }
        }
        let goal = (target / CLUSTER) as usize;
        let mut dist = vec![i128::MAX; count];
        dist[goal] = 0;
        let mut q = BinaryHeap::from([Reverse((0i128, goal))]);
        while let Some(Reverse((d, c))) = q.pop() {
            if d != dist[c] {
                continue;
            }
            for (&n, &cost) in &edges[c] {
                let nd = d.saturating_add(cost);
                if nd < dist[n] {
                    dist[n] = nd;
                    q.push(Reverse((nd, n)));
                }
            }
        }
        dist
    }

    /// Двухуровневый поиск пути (`HPA*` на кластерах + fallback `A*` для малых графов) с кэшем по `access_version`.
    pub fn route(
        &mut self,
        c: CountryId,
        start: ProvinceId,
        entry: Option<ProvinceId>,
        target: ProvinceId,
    ) -> Option<Vec<ProvinceId>> {
        if !self.passable(c, start)
            || !self.passable(c, target)
            || (target as usize) >= self.graph.province_count()
        {
            return None;
        }
        if start == target {
            return Some(Vec::new());
        }
        if self.military.routes_version != self.military.access_version {
            self.military.routes.clear();
            self.military.routes_version = self.military.access_version;
        }
        let key = (c, start, entry, target);
        if let Some(path) = self.military.routes.get(&key) {
            return Some(path.clone());
        }

        let h = self.cluster_bounds(target);
        let mut q = BinaryHeap::from([Reverse((0i128, start, entry, 0i128))]);
        let mut dist = BTreeMap::from([((start, entry), 0i128)]);
        let mut parent = BTreeMap::new();

        while let Some(Reverse((_, p, prev, d))) = q.pop() {
            let state = (p, prev);
            if dist.get(&state) != Some(&d) {
                continue;
            }
            if p == target {
                let mut path = Vec::new();
                let mut node = state;
                while let Some(&back) = parent.get(&node) {
                    path.push(node.0);
                    node = back;
                }
                path.reverse();
                self.military.routes.insert(key, path.clone());
                return Some(path);
            }
            for &n in self.graph.neighbors_of(p) {
                if !self.legal_step(c, prev, p, n) {
                    continue;
                }
                let next = (n, Some(p));
                let g = d.saturating_add(i128::from(self.edge_cost(p, n).raw()));
                if dist.get(&next).is_none_or(|&old| g < old) {
                    let h_val = h.get((n / CLUSTER) as usize).copied().unwrap_or(0);
                    dist.insert(next, g);
                    parent.insert(next, state);
                    q.push(Reverse((g.saturating_add(h_val), n, Some(p), g)));
                }
            }
        }
        None
    }
}
