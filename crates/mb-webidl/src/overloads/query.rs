use super::*;
/// Die normative Reihenfolge: volle Deklaration, variadische Erweiterungen,
/// danach kürzere optionale Präfixe, jeweils pro ursprünglichem Callable.
#[derive(Debug)]
pub struct Effective<'a, 's> {
    binding: Binding<'a, 's>,
    maximum: usize,
    callable: usize,
    phase: u8,
    next_width: usize,
    remaining: usize,
}
impl<'a, 's> Binding<'a, 's> {
    pub fn effective_within(
        self,
        argument_count: usize,
        budget: &Budget,
    ) -> Result<Effective<'a, 's>, Error> {
        spend(budget, 0, None)?;
        let group = &self.catalog.groups[self.group];
        let maximum = if group.variadic {
            group.maximum.max(argument_count)
        } else {
            group.maximum
        };
        if maximum > self.catalog.limits.arity {
            return Err(error(ErrorKind::Limit(Limit::Arity), None));
        }
        let mut count = 0;
        for &id in &group.callables {
            let callable = self.catalog.callable(id).expect("Callable");
            let n = callable.arguments.len();
            let extra = if callable.variadic { maximum - n } else { 0 };
            let rows = 1usize
                .checked_add(extra)
                .and_then(|v| v.checked_add(n - callable.minimum))
                .ok_or_else(|| error(ErrorKind::Limit(Limit::Entries), Some(&callable.location)))?;
            count = reserve(
                count,
                rows,
                self.catalog.limits.entries,
                Limit::Entries,
                Some(&callable.location),
                budget,
            )?;
        }
        spend(budget, count as u64, None)?;
        Ok(Effective {
            binding: self,
            maximum,
            callable: 0,
            phase: 0,
            next_width: 0,
            remaining: count,
        })
    }
    pub fn candidates_within(
        self,
        argument_count: usize,
        budget: &Budget,
    ) -> Result<Candidates<'a, 's>, Error> {
        self.candidates_filtered_within(argument_count, |_| true, budget)
    }
    /// Der Host kann vor der Anzahlauswahl nicht sichtbare Callables entfernen.
    /// Die Funktion führt selbst keine Realm-, Sicherheits- oder JS-Wertprüfung aus.
    pub fn candidates_filtered_within(
        self,
        argument_count: usize,
        mut eligible: impl FnMut(CallableId) -> bool,
        budget: &Budget,
    ) -> Result<Candidates<'a, 's>, Error> {
        spend(budget, 0, None)?;
        let group = &self.catalog.groups[self.group];
        let mut maximum = 0;
        let mut variadic = false;
        // Sichtbarkeit beeinflusst auch die Maximalzahl; keine verworfene breite
        // Signatur darf das Abschneiden überzähliger Argumente beeinflussen.
        let mut active = Vec::new();
        for &id in &group.callables {
            spend(budget, 1, None)?;
            let allowed = eligible(id);
            spend(budget, 0, None)?;
            if allowed {
                reserve(
                    active.len(),
                    1,
                    self.catalog.limits.entries,
                    Limit::Entries,
                    None,
                    budget,
                )?;
                let c = self.catalog.callable(id).expect("Callable");
                maximum = maximum.max(c.arguments.len());
                variadic |= c.variadic;
                active.push(id);
            }
        }
        let count = if variadic {
            argument_count
        } else {
            argument_count.min(maximum)
        };
        if count > self.catalog.limits.arity {
            return Err(error(ErrorKind::Limit(Limit::Arity), None));
        }
        let mut entries = Vec::new();
        for id in active {
            let c = self.catalog.callable(id).expect("Callable");
            spend(budget, 1, Some(&c.location))?;
            if count >= c.minimum && (c.variadic || count <= c.arguments.len()) {
                reserve(
                    entries.len(),
                    1,
                    self.catalog.limits.entries,
                    Limit::Entries,
                    Some(&c.location),
                    budget,
                )?;
                entries.push(Tuple {
                    catalog: self.catalog,
                    callable: id,
                    width: count,
                });
            }
        }
        Ok(Candidates { count, entries })
    }
}
impl<'a, 's> Iterator for Effective<'a, 's> {
    type Item = Tuple<'a, 's>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let group = &self.binding.catalog.groups[self.binding.group];
        loop {
            let id = *group.callables.get(self.callable)?;
            let c = self.binding.catalog.callable(id).expect("Callable");
            let n = c.arguments.len();
            let width = match self.phase {
                0 => {
                    self.phase = 1;
                    self.next_width = n;
                    Some(n)
                }
                1 => {
                    if c.variadic && self.next_width < self.maximum {
                        self.next_width += 1;
                        Some(self.next_width)
                    } else {
                        self.phase = 2;
                        self.next_width = n;
                        None
                    }
                }
                _ => {
                    if self.next_width > c.minimum {
                        self.next_width -= 1;
                        Some(self.next_width)
                    } else {
                        self.callable += 1;
                        self.phase = 0;
                        None
                    }
                }
            };
            if let Some(width) = width {
                self.remaining -= 1;
                return Some(Tuple {
                    catalog: self.binding.catalog,
                    callable: id,
                    width,
                });
            }
        }
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}
impl ExactSizeIterator for Effective<'_, '_> {}
impl std::iter::FusedIterator for Effective<'_, '_> {}
