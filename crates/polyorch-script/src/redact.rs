/// Streaming literal secret redactor with a bounded overlap buffer.
pub(crate) struct Redactor {
    secrets: Vec<(String, String)>,
    pending: String,
}

impl Redactor {
    pub(crate) fn new(secrets: &[(String, String)]) -> Self {
        let mut values: Vec<(String, String)> = secrets
            .iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, value)| (value.clone(), format!("<redacted:{name}>")))
            .collect();
        values.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        Self {
            secrets: values,
            pending: String::new(),
        }
    }

    fn find_match(&self, text: &str) -> Option<(usize, usize, String)> {
        let mut best: Option<(usize, usize, String)> = None;
        for (value, placeholder) in &self.secrets {
            if let Some(pos) = text.find(value.as_str()) {
                let end = pos + value.len();
                let replace = match &best {
                    Some((best_pos, _, _)) if *best_pos < pos => false,
                    Some((best_pos, _, _)) if *best_pos == pos => {
                        let best_len = best.as_ref().map(|(_, e, _)| e - best_pos).unwrap_or(0);
                        value.len() > best_len
                    }
                    _ => true,
                };
                if replace {
                    best = Some((pos, end, placeholder.clone()));
                }
            }
        }
        best
    }

    fn hold_len(&self, text: &str) -> usize {
        let mut hold = 0usize;
        for (value, _) in &self.secrets {
            let max = value.len().min(text.len() + 1);
            for k in (1..max).rev() {
                if k <= hold || !value.is_char_boundary(k) {
                    continue;
                }
                if text.ends_with(&value[..k]) {
                    hold = k;
                    break;
                }
            }
        }
        hold
    }

    fn drain(&mut self, flush: bool) -> String {
        let mut out = String::new();
        loop {
            if let Some((start, end, placeholder)) = self.find_match(&self.pending) {
                out.push_str(&self.pending[..start]);
                out.push_str(&placeholder);
                self.pending.drain(..end);
                continue;
            }
            if flush {
                out.push_str(&self.pending);
                self.pending.clear();
                break;
            }
            let hold = self.hold_len(&self.pending);
            let mut cut = self.pending.len().saturating_sub(hold);
            while cut < self.pending.len() && !self.pending.is_char_boundary(cut) {
                cut += 1;
            }
            if cut > 0 {
                out.push_str(&self.pending[..cut]);
                self.pending.drain(..cut);
            }
            break;
        }
        out
    }

    pub(crate) fn push(&mut self, chunk: &str) -> String {
        self.pending.push_str(chunk);
        self.drain(false)
    }

    pub(crate) fn finish(&mut self) -> String {
        let out = self.drain(true);
        self.pending.clear();
        out
    }
}

pub(crate) fn redact_text(secrets: &[(String, String)], text: &str) -> String {
    let mut r = Redactor::new(secrets);
    let mut out = r.push(text);
    out.push_str(&r.finish());
    out
}

/// Bounded redacted log collector. The redactor carries its overlap buffer
/// across chunks so literals split across calls are still replaced.
pub(crate) struct LogCollector {
    redactor: Redactor,
    buffer: String,
    limit: usize,
    exceeded: bool,
}

impl LogCollector {
    pub(crate) fn new(secrets: &[(String, String)], limit: usize) -> Self {
        Self {
            redactor: Redactor::new(secrets),
            buffer: String::new(),
            limit,
            exceeded: false,
        }
    }

    fn append(&mut self, text: &str) -> bool {
        if self.exceeded {
            return false;
        }
        if self.buffer.len().saturating_add(text.len()) > self.limit {
            let remaining = self.limit.saturating_sub(self.buffer.len());
            let mut end = remaining.min(text.len());
            while end > 0 && !text.is_char_boundary(end) {
                end -= 1;
            }
            self.buffer.push_str(&text[..end]);
            self.exceeded = true;
            return false;
        }
        self.buffer.push_str(text);
        true
    }

    pub(crate) fn push_message(&mut self, message: &str) -> bool {
        let mut chunk = String::with_capacity(message.len() + 1);
        chunk.push_str(message);
        chunk.push('\n');
        let redacted = self.redactor.push(&chunk);
        self.append(&redacted)
    }

    pub(crate) fn finish(mut self) -> (Vec<String>, bool) {
        let tail = self.redactor.finish();
        self.append(&tail);
        let lines = self.buffer.lines().map(str::to_string).collect();
        (lines, self.exceeded)
    }
}
