//! Tiempos de etapa en stderr con `MCVIEW_TIMINGS=1` (T-RUST-19BW).

use std::io::Write;
use std::time::Instant;

pub(crate) const ENV: &str = "MCVIEW_TIMINGS";

pub(crate) fn enabled() -> bool {
    std::env::var(ENV).ok().as_deref() == Some("1")
}

pub(crate) struct Stage {
    name: &'static str,
    start: Instant,
}

impl Stage {
    pub(crate) fn new(name: &'static str) -> Self {
        Stage {
            name,
            start: Instant::now(),
        }
    }

    pub(crate) fn end(self) {
        if enabled() {
            let ms = self.start.elapsed().as_secs_f64() * 1000.0;
            let _ = writeln!(std::io::stderr(), "mcview_timing {} {:.1}ms", self.name, ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn habilitado_solo_con_variable() {
        let _env = crate::test_env::lock();
        std::env::remove_var(ENV);
        assert!(!enabled());
        std::env::set_var(ENV, "1");
        assert!(enabled());
        std::env::remove_var(ENV);
    }

    #[test]
    fn stage_imprime_formato() {
        let _env = crate::test_env::lock();
        std::env::set_var(ENV, "1");
        Stage::new("unit_stage").end();
        std::env::remove_var(ENV);
    }
}