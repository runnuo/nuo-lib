use serde::Deserialize;

// Internally tagged enums also accept positional arrays by default. Require
// explicit field names, particularly for capture consent. Reuse the map
// directly so duplicate fields remain visible to the inner deserializer.
pub(crate) fn object<'de, T, D>(de: D) -> Result<T, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
    use std::marker::PhantomData;

    struct Object<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a message object")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<T, M::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    // Serde can quote a malformed field in an error that is later logged.
    de.deserialize_map(Object(PhantomData))
        .map_err(|_| serde::de::Error::custom("invalid message object"))
}

// Serde's internally tagged unit variants otherwise ignore extra fields,
// including an unexpected audio payload on an interrupt or terminal event.
pub(crate) fn empty_payload<'de, D: serde::Deserializer<'de>>(de: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    Empty::deserialize(de).map(|_| ())
}
