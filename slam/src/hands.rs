//! Large work, shared among several threads.

/// How many. Always as many, so that the result is the same everywhere.
pub const HANDS: usize = 4;

/// Does something with everything in a list, and gives the results in the same
/// order. With `few` things or less, it is not worth sharing them.
pub fn shared<T: Sync, R: Send>(items: &[T], few: usize, work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.len() <= few {
        return items.iter().map(work).collect();
    }
    let each = items.len().div_ceil(HANDS);
    let work = &work;
    std::thread::scope(|scope| {
        let hands: Vec<_> = items.chunks(each).map(|some| scope.spawn(move || some.iter().map(work).collect::<Vec<R>>())).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_changes_places() {
        let items: Vec<usize> = (0..103).collect();
        for few in [0, 200] {
            assert_eq!(shared(&items, few, |i| i * i), items.iter().map(|i| i * i).collect::<Vec<_>>());
        }
        assert!(shared(&[] as &[usize], 0, |i| *i).is_empty());
    }
}
