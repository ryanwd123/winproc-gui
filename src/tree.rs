//! Parent/child structure of a set of processes, for the tree view.
//!
//! Works on (PID, parent PID, create time) triples so it can be tested without
//! real processes. A process's parent is the process with its parent PID, but
//! only if that one is in the same set and is not younger than it: Windows
//! reuses PIDs, and a younger "parent" is a new process that got the old number.

use std::collections::HashMap;

pub struct Forest {
    /// Indices of the processes with no parent in the set.
    pub roots: Vec<usize>,
    /// Direct children of each process.
    pub kids: Vec<Vec<usize>>,
    /// Every process, children before their parents (for adding up subtrees).
    pub post: Vec<usize>,
}

pub fn forest(ids: &[(u32, u32, u64)]) -> Forest {
    let n = ids.len();
    let by_pid: HashMap<u32, usize> = ids.iter().enumerate().map(|(i, p)| (p.0, i)).collect();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    for (i, &(_, ppid, created)) in ids.iter().enumerate() {
        if let Some(&p) = by_pid.get(&ppid)
            && p != i
            && ids[p].2 <= created
        {
            parent[i] = Some(p);
        }
    }
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots = Vec::new();
    for (i, p) in parent.iter().enumerate() {
        match p {
            Some(p) => kids[*p].push(i),
            None => roots.push(i),
        }
    }
    // Pre-order from the roots; reversed, children come before parents.
    let mut seen = vec![false; n];
    let mut pre = Vec::with_capacity(n);
    let mut stack: Vec<usize> = roots.iter().rev().copied().collect();
    let walk = |stack: &mut Vec<usize>, seen: &mut Vec<bool>, pre: &mut Vec<usize>, kids: &[Vec<usize>]| {
        while let Some(i) = stack.pop() {
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            pre.push(i);
            stack.extend(kids[i].iter().rev());
        }
    };
    walk(&mut stack, &mut seen, &mut pre, &kids);
    // Processes with equal create times could point at each other (a cycle with
    // no root). Unlikely, but never lose a process: make each such one a root.
    for i in 0..n {
        if !seen[i] {
            if let Some(p) = parent[i] {
                kids[p].retain(|&k| k != i);
            }
            roots.push(i);
            stack.push(i);
            walk(&mut stack, &mut seen, &mut pre, &kids);
        }
    }
    pre.reverse();
    Forest { roots, kids, post: pre }
}

/// One visible row of the tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub index: usize,
    pub depth: u16,
}

/// The rows to show, parents before their children, in the order of `roots`
/// and `kids`. The children of a process for which `collapsed` is true are left out.
pub fn flatten(f: &Forest, collapsed: impl Fn(usize) -> bool) -> Vec<Row> {
    let mut out = Vec::with_capacity(f.post.len());
    let mut stack: Vec<Row> = f.roots.iter().rev().map(|&index| Row { index, depth: 0 }).collect();
    while let Some(r) = stack.pop() {
        out.push(r);
        if !collapsed(r.index) {
            let depth = r.depth.saturating_add(1);
            stack.extend(f.kids[r.index].iter().rev().map(|&index| Row { index, depth }));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // terminal(10) -> pwsh(20) -> app(30), terminal -> conhost(21); explorer(5)
    // started terminal but is listed after it; 40 claims parent 20 but is older
    // (the PID 20 was reused).
    fn sample() -> Vec<(u32, u32, u64)> {
        vec![(10, 5, 100), (20, 10, 200), (30, 20, 300), (21, 10, 210), (5, 1, 50), (40, 20, 150)]
    }

    #[test]
    fn parents_and_roots() {
        let f = forest(&sample());
        assert_eq!(f.roots, vec![4, 5]);
        assert_eq!(f.kids[4], vec![0]);
        assert_eq!(f.kids[0], vec![1, 3]);
        assert_eq!(f.kids[1], vec![2]);
        assert!(f.kids[5].is_empty());
    }

    #[test]
    fn post_order_puts_children_first() {
        let f = forest(&sample());
        assert_eq!(f.post.len(), 6);
        let pos = |i| f.post.iter().position(|&x| x == i).unwrap();
        for (p, ks) in f.kids.iter().enumerate() {
            for &k in ks {
                assert!(pos(k) < pos(p));
            }
        }
    }

    #[test]
    fn flatten_with_and_without_collapse() {
        let f = forest(&sample());
        let rows: Vec<(usize, u16)> = flatten(&f, |_| false).iter().map(|r| (r.index, r.depth)).collect();
        assert_eq!(rows, vec![(4, 0), (0, 1), (1, 2), (2, 3), (3, 2), (5, 0)]);
        let rows: Vec<usize> = flatten(&f, |i| i == 1).iter().map(|r| r.index).collect();
        assert_eq!(rows, vec![4, 0, 1, 3, 5]);
        let rows: Vec<usize> = flatten(&f, |i| i == 4).iter().map(|r| r.index).collect();
        assert_eq!(rows, vec![4, 5]);
    }

    #[test]
    fn self_parent_and_cycles_stay_listed() {
        // The idle process is its own parent; 7 and 8 name each other with equal times.
        let ids = vec![(0, 0, 0), (4, 0, 0), (7, 8, 5), (8, 7, 5)];
        let f = forest(&ids);
        assert_eq!(f.kids[0], vec![1]);
        let rows = flatten(&f, |_| false);
        let mut idx: Vec<usize> = rows.iter().map(|r| r.index).collect();
        idx.sort();
        assert_eq!(idx, vec![0, 1, 2, 3]);
    }
}
