//! Streaming literal secret redaction.

use std::collections::BTreeMap;

/// Redacts known literal secret values with `<redacted:NAME>`.
#[derive(Clone, Debug, Default)]
pub struct SecretRedactor {
    /// (value bytes, name), sorted longest value first then by name.
    secrets: Vec<(Vec<u8>, String)>,
}

impl SecretRedactor {
    pub fn new<I, N, V>(secrets: I) -> Self
    where
        I: IntoIterator<Item = (N, V)>,
        N: Into<String>,
        V: Into<String>,
    {
        // Last declaration wins for duplicate names; empty values are never redacted.
        let mut by_name: BTreeMap<String, String> = BTreeMap::new();
        for (name, value) in secrets {
            let name = name.into();
            let value = value.into();
            if !name.is_empty() && !value.is_empty() {
                by_name.insert(name, value);
            }
        }
        let mut secrets: Vec<(Vec<u8>, String)> = by_name
            .into_iter()
            .map(|(name, value)| (value.into_bytes(), name))
            .collect();
        // Longest value first so an overlapping shorter secret cannot win at the same position.
        secrets.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.1.cmp(&b.1)));
        Self { secrets }
    }

    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.secrets.iter().map(|(_, n)| n.clone()).collect();
        names.sort();
        names
    }

    pub fn redact(&self, input: &str) -> String {
        String::from_utf8_lossy(&self.redact_bytes(input.as_bytes())).into_owned()
    }

    pub fn redact_bytes(&self, input: &[u8]) -> Vec<u8> {
        if self.secrets.is_empty() {
            return input.to_vec();
        }
        let mut out = Vec::with_capacity(input.len());
        let mut i = 0;
        while i < input.len() {
            if let Some((value, name)) =
                self.secrets.iter().find(|(v, _)| input[i..].starts_with(v))
            {
                out.extend_from_slice(b"<redacted:");
                out.extend_from_slice(name.as_bytes());
                out.push(b'>');
                i += value.len();
            } else {
                out.push(input[i]);
                i += 1;
            }
        }
        out
    }

    /// Create a streaming redactor that preserves possible secret prefixes across chunks.
    pub fn stream(&self) -> RedactionStream<'_> {
        RedactionStream {
            redactor: self,
            pending: Vec::new(),
        }
    }
}

/// Stateful redaction stream for chunk boundaries.
pub struct RedactionStream<'a> {
    redactor: &'a SecretRedactor,
    pending: Vec<u8>,
}

impl RedactionStream<'_> {
    /// Feed a chunk and return the safely redacted output available so far.
    pub fn push(&mut self, chunk: &str) -> String {
        String::from_utf8_lossy(&self.push_bytes(chunk.as_bytes())).into_owned()
    }

    pub fn push_bytes(&mut self, chunk: &[u8]) -> Vec<u8> {
        if self.redactor.secrets.is_empty() {
            return chunk.to_vec();
        }
        self.pending.extend_from_slice(chunk);
        let mut out = Vec::with_capacity(self.pending.len());
        let mut i = 0;
        while i < self.pending.len() {
            if let Some((value, name)) = self
                .redactor
                .secrets
                .iter()
                .find(|(value, _)| self.pending[i..].starts_with(value))
            {
                // If a shorter complete secret is also a prefix of a longer secret
                // that could still be completed by a future chunk, wait for it.
                let rest = &self.pending[i..];
                let could_extend = self.redactor.secrets.iter().any(|(longer, _)| {
                    longer.len() > value.len()
                        && longer.starts_with(value)
                        && longer.starts_with(rest)
                });
                if could_extend {
                    break;
                }
                out.extend_from_slice(b"<redacted:");
                out.extend_from_slice(name.as_bytes());
                out.push(b'>');
                i += value.len();
                continue;
            }
            let remaining = &self.pending[i..];
            if self
                .redactor
                .secrets
                .iter()
                .any(|(value, _)| value.len() > remaining.len() && value.starts_with(remaining))
            {
                break;
            }
            out.push(self.pending[i]);
            i += 1;
        }
        self.pending = self.pending[i..].to_vec();
        out
    }

    /// Flush any retained suffix.
    pub fn finish(mut self) -> String {
        String::from_utf8_lossy(&self.finish_bytes()).into_owned()
    }

    pub fn finish_bytes(&mut self) -> Vec<u8> {
        let out = self.redactor.redact_bytes(&self.pending);
        self.pending.clear();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_literals_and_overlaps() {
        let r = SecretRedactor::new([("SHORT", "abc"), ("LONG", "abcdef")]);
        assert_eq!(r.redact("xabcdefyabc"), "x<redacted:LONG>y<redacted:SHORT>");
        assert_eq!(r.names(), vec!["LONG".to_string(), "SHORT".to_string()]);
    }

    #[test]
    fn streaming_across_chunk_boundaries() {
        let r = SecretRedactor::new([("TOKEN", "s3cr3t-value")]);
        let mut s = r.stream();
        let mut out = String::new();
        for chunk in ["out s3c", "r3t-", "val", "ue tail s3cr3t-value"] {
            out.push_str(&s.push(chunk));
        }
        out.push_str(&s.finish());
        assert_eq!(out, "out <redacted:TOKEN> tail <redacted:TOKEN>");
        assert!(!out.contains("s3cr3t"));
    }

    #[test]
    fn streaming_overlapping_repeats_never_leak() {
        let r = SecretRedactor::new([("A", "aaaa"), ("B", "aaa")]);
        let mut s = r.stream();
        let mut out = String::new();
        for chunk in ["a", "a", "a", "a", "a", "x aa", "aa"] {
            out.push_str(&s.push(chunk));
        }
        out.push_str(&s.finish());
        assert!(!out.contains("aaaa"));
        assert_eq!(out, "<redacted:A>ax <redacted:A>");
    }

    #[test]
    fn empty_secret_ignored_and_multibyte_safe() {
        let r = SecretRedactor::new([("EMPTY", ""), ("CLE", "clé-secrète")]);
        let mut s = r.stream();
        let a = s.push("pré clé-");
        let b = s.push("secrète fin");
        let c = s.finish();
        assert_eq!(format!("{a}{b}{c}"), "pré <redacted:CLE> fin");
    }
}
