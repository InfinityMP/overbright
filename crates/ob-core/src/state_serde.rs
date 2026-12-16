//! Serde helpers for the world's state (the world state file, ob-world `replay::state_file`,
//! docs/developing/state-file.md).
//!
//! - [`entries`]: a map written as its entries in key order, a sequence of (key, value) pairs
//!   (`#[serde(with = "ob_core::state_serde::entries")]`): the same map gives the same bytes whatever its hasher's
//!   seed (the same state, the same file), and keys that are no strings (tuples) still go into the file's JSON dump.
//! - [`array`]: a `[T; N]` of any length (`#[serde(with = "ob_core::state_serde::array")]`; serde's own arrays stop
//!   at 32 and take no const generic), written as a tuple of its N items.

/// A map as its entries in key order.
pub mod entries {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<'a, S, M, K, V>(map: &'a M, s: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        &'a M: IntoIterator<Item = (&'a K, &'a V)>,
        K: Serialize + Ord + 'a,
        V: Serialize + 'a,
    {
        let mut all: Vec<(&K, &V)> = map.into_iter().collect();
        all.sort_by(|a, b| a.0.cmp(b.0));
        s.collect_seq(all)
    }

    pub fn deserialize<'de, D, M, K, V>(d: D) -> Result<M, D::Error>
    where
        D: Deserializer<'de>,
        M: FromIterator<(K, V)>,
        K: Deserialize<'de>,
        V: Deserialize<'de>,
    {
        Ok(Vec::<(K, V)>::deserialize(d)?.into_iter().collect())
    }
}

/// A `[T; N]` as a tuple of its N items.
pub mod array {
    use serde::de::{Deserializer, Error, SeqAccess, Visitor};
    use serde::ser::{SerializeTuple, Serializer};
    use serde::{Deserialize, Serialize};

    pub fn serialize<S: Serializer, T: Serialize, const N: usize>(a: &[T; N], s: S) -> Result<S::Ok, S::Error> {
        let mut t = s.serialize_tuple(N)?;
        for x in a {
            t.serialize_element(x)?;
        }
        t.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
        d: D,
    ) -> Result<[T; N], D::Error> {
        struct V<T, const N: usize>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for V<T, N> {
            type Value = [T; N];
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(f, "an array of {N}")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<[T; N], A::Error> {
                let mut v = Vec::with_capacity(N);
                for i in 0..N {
                    v.push(seq.next_element()?.ok_or_else(|| A::Error::invalid_length(i, &self))?);
                }
                v.try_into().map_err(|_| A::Error::custom("array length"))
            }
        }
        d.deserialize_tuple(N, V::<T, N>(std::marker::PhantomData))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct M(#[serde(with = "entries")] HashMap<(u32, u32), u32>);

    #[test]
    fn the_same_entries_give_the_same_text_in_any_insertion_order_and_read_back() {
        let a: HashMap<(u32, u32), u32> = (0..64).map(|i| ((i, i % 5), i * 3)).collect();
        let b: HashMap<(u32, u32), u32> = (0..64).rev().map(|i| ((i, i % 5), i * 3)).collect();
        let (ja, jb) = (serde_json::to_string(&M(a.clone())).unwrap(), serde_json::to_string(&M(b)).unwrap());
        assert_eq!(ja, jb);
        assert_eq!(serde_json::from_str::<M>(&ja).unwrap(), M(a), "and reads back");
    }

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct A<const N: usize>(#[serde(with = "array")] [f32; N]);

    #[test]
    fn an_array_of_any_length_round_trips() {
        let a = A::<40>(std::array::from_fn(|i| i as f32 * 0.5));
        let back: A<40> = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        assert_eq!(back, a);
    }
}
