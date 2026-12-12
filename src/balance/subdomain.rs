use std::borrow::Cow;

use crate::metrics::coupling::CouplingMetrics;
use crate::metrics::target::ModuleIndex;

impl ModuleIndex<'_> {
    pub(crate) fn effective_coupling<'a>(
        &self,
        edge: &'a CouplingMetrics,
    ) -> Cow<'a, CouplingMetrics> {
        let mut effective = Cow::Borrowed(edge);
        let volatility = self.effective_volatility(edge);
        if volatility != edge.volatility {
            effective.to_mut().volatility = volatility;
        }
        effective
    }
}
