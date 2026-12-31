//! `TypeFacts::deferred_receivers` on disk: one row per `x.m()` makes this
//! the longest list of a file, so rows and steps are arrays without keys.

use crate::{DeferredReceiver, ReceiverStep};
use serde::{de::Error, Deserialize, Deserializer, Serializer};
use serde::ser::{Serialize, SerializeSeq};

/// Written after a return that is not unwrapped.
const WRAPPED: &str = "w";
/// T-RUST-19GY devolución 2: quinto elemento de la fila solo cuando
/// `exact_construction` es verdadera; sin él la fila es la de siempre.
const EXACTA: &str = "ctor";

/// Una fila como secuencia de 4 elementos, o de 5 si lleva la marca.
struct Fila<'a>(&'a DeferredReceiver);

impl Serialize for Fila<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let d = self.0;
        let mut seq = s.serialize_seq(Some(4 + d.exact_construction as usize))?;
        seq.serialize_element(&d.line)?;
        seq.serialize_element(&d.method)?;
        seq.serialize_element(&d.receiver)?;
        seq.serialize_element(&d.steps.iter().map(write).collect::<Vec<_>>())?;
        if d.exact_construction {
            seq.serialize_element(EXACTA)?;
        }
        seq.end()
    }
}

/// Fila leída: acepta la forma vieja de 4 y la nueva de 5.
struct FilaLeida(DeferredReceiver);

impl<'de> Deserialize<'de> for FilaLeida {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visita;
        impl<'de> serde::de::Visitor<'de> for Visita {
            type Value = FilaLeida;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("una fila [línea, método, receptor, pasos]")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let line: u32 = seq.next_element()?.ok_or_else(|| A::Error::custom("fila"))?;
                let method: String = seq.next_element()?.ok_or_else(|| A::Error::custom("fila"))?;
                let receiver: String =
                    seq.next_element()?.ok_or_else(|| A::Error::custom("fila"))?;
                let pasos: Vec<Vec<String>> =
                    seq.next_element()?.ok_or_else(|| A::Error::custom("fila"))?;
                let marca: Option<String> = seq.next_element()?;
                let exact_construction = match marca.as_deref() {
                    None => false,
                    Some(EXACTA) => true,
                    Some(_) => return Err(A::Error::custom("marca")),
                };
                let steps = pasos
                    .into_iter()
                    .map(|p| read(p).ok_or_else(|| A::Error::custom("step")))
                    .collect::<Result<_, _>>()?;
                Ok(FilaLeida(DeferredReceiver {
                    line,
                    method,
                    receiver,
                    steps,
                    exact_construction,
                }))
            }
        }
        d.deserialize_seq(Visita)
    }
}

pub fn serialize<S: Serializer>(rows: &[DeferredReceiver], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(rows.iter().map(Fila))
}

pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<DeferredReceiver>, D::Error> {
    Vec::<FilaLeida>::deserialize(d)?.into_iter().map(|f| Ok(f.0)).collect()
}

fn write(step: &ReceiverStep) -> Vec<String> {
    let row = |tag: &str, parts: &[&String], unwrapped: bool| {
        let end = (!unwrapped).then(|| WRAPPED.to_owned());
        std::iter::once(tag.to_owned()).chain(parts.iter().map(|p| (*p).clone())).chain(end).collect()
    };
    match step {
        ReceiverStep::Root { name, path } => row("t", &[name, path], true),
        ReceiverStep::Field { field, index: None } => row("f", &[field], true),
        ReceiverStep::Field { field, index: Some(i) } => row("f", &[field, &i.to_string()], true),
        ReceiverStep::MethodReturn { method, unwrapped } => row("m", &[method], *unwrapped),
        ReceiverStep::AssocReturn { owner, owner_path, method, unwrapped } => {
            row("a", &[owner, owner_path, method], *unwrapped)
        }
        ReceiverStep::FreeReturn { name, module, unwrapped } => row("r", &[name, module], *unwrapped),
        ReceiverStep::Super { owner, owner_path } => row("s", &[owner, owner_path], true),
        ReceiverStep::Construct => row("c", &[], true),
    }
}

fn read(row: Vec<String>) -> Option<ReceiverStep> {
    let mut row = row.into_iter();
    let tag = row.next()?;
    let mut part = || row.next();
    Some(match tag.as_str() {
        "t" => ReceiverStep::Root { name: part()?, path: part()? },
        "f" => {
            let field = part()?;
            let index = part().map(|i| i.parse().ok()).map_or(Some(None), |i| i.map(Some))?;
            ReceiverStep::Field { field, index }
        }
        "m" => ReceiverStep::MethodReturn { method: part()?, unwrapped: part().is_none() },
        "a" => ReceiverStep::AssocReturn {
            owner: part()?,
            owner_path: part()?,
            method: part()?,
            unwrapped: part().is_none(),
        },
        "r" => ReceiverStep::FreeReturn { name: part()?, module: part()?, unwrapped: part().is_none() },
        "s" => ReceiverStep::Super { owner: part()?, owner_path: part()? },
        "c" => ReceiverStep::Construct,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TypeFacts;

    #[test]
    fn every_step_survives_the_round_trip() {
        let t = |s: &str| s.to_owned();
        let steps = vec![
            ReceiverStep::Root { name: t("Crate"), path: t("shop::Crate") },
            ReceiverStep::Field { field: t("lid"), index: None },
            ReceiverStep::Field { field: t("0"), index: Some(3) },
            ReceiverStep::MethodReturn { method: t("open"), unwrapped: true },
            ReceiverStep::MethodReturn { method: t("open"), unwrapped: false },
            ReceiverStep::AssocReturn {
                owner: t("Crate"),
                owner_path: t(""),
                method: t("new"),
                unwrapped: false,
            },
            ReceiverStep::FreeReturn { name: t("make"), module: t("shop"), unwrapped: true },
            ReceiverStep::Super { owner: t("Mezcla"), owner_path: t("Mezcla") },
        ];
        let row = DeferredReceiver {
            line: 7,
            method: t("keep"),
            receiver: t("\"x\""),
            steps,
            exact_construction: true,
        };
        let facts = TypeFacts { deferred_receivers: vec![row], ..TypeFacts::default() };
        let text = serde_json::to_string(&facts).unwrap();
        assert_eq!(serde_json::from_str::<TypeFacts>(&text).unwrap(), facts);
    }

    #[test]
    fn una_fila_vieja_sin_marca_lee_como_no_exacta() {
        let text = r#"{"deferred_receivers":[[1,"m","x",[["t","Caja","m::Caja"]]]]}"#;
        let facts: TypeFacts = serde_json::from_str(text).unwrap();
        assert_eq!(facts.deferred_receivers[0].exact_construction, false);
        // Y al escribirla no lleva el quinto elemento, como antes.
        assert_eq!(serde_json::to_string(&facts).unwrap(), text);
    }

    #[test]
    fn an_unknown_step_is_an_error_and_not_an_empty_list() {
        let text = r#"{"deferred_receivers":[[1,"m","x",[["z"]]]]}"#;
        assert!(serde_json::from_str::<TypeFacts>(text).is_err());
    }
}
