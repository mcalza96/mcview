//! `TypeFacts::deferred_receivers` on disk: one row per `x.m()` makes this
//! the longest list of a file, so rows and steps are arrays without keys.

use crate::{DeferredReceiver, ReceiverStep};
use serde::{de::Error, Deserialize, Deserializer, Serializer};

type Row<S> = (u32, S, S, Vec<Vec<S>>);

/// Written after a return that is not unwrapped.
const WRAPPED: &str = "w";

pub fn serialize<S: Serializer>(rows: &[DeferredReceiver], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(rows.iter().map(|d| -> Row<String> {
        (d.line, d.method.clone(), d.receiver.clone(), d.steps.iter().map(write).collect())
    }))
}

pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<DeferredReceiver>, D::Error> {
    Vec::<Row<String>>::deserialize(d)?
        .into_iter()
        .map(|(line, method, receiver, steps)| {
            let steps = steps.into_iter().map(|s| read(s).ok_or_else(|| D::Error::custom("step")));
            Ok(DeferredReceiver { line, method, receiver, steps: steps.collect::<Result<_, _>>()? })
        })
        .collect()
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
        let row = DeferredReceiver { line: 7, method: t("keep"), receiver: t("\"x\""), steps };
        let facts = TypeFacts { deferred_receivers: vec![row], ..TypeFacts::default() };
        let text = serde_json::to_string(&facts).unwrap();
        assert_eq!(serde_json::from_str::<TypeFacts>(&text).unwrap(), facts);
    }

    #[test]
    fn an_unknown_step_is_an_error_and_not_an_empty_list() {
        let text = r#"{"deferred_receivers":[[1,"m","x",[["z"]]]]}"#;
        assert!(serde_json::from_str::<TypeFacts>(text).is_err());
    }
}
