//! The lines of the trace, and finding some of them.

use super::Kind;
use crate::can::CanFrame;

/// So many lines are kept; then the oldest fifth goes.
const MOST: usize = 50_000;

pub struct Line {
    pub t: String,
    pub kind: Kind,
    /// Words, or what the frame means.
    pub text: String,
    pub frame: Option<CanFrame>,
    /// Another node has acknowledged it.
    pub acked: bool,
}

impl Line {
    pub fn new(t: String, kind: Kind, text: String) -> Self {
        Line { t, kind, text, frame: None, acked: false }
    }

    /// As it is written to files.
    pub fn full_text(&self) -> String {
        match &self.frame {
            Some(f) if self.text.is_empty() => f.display(),
            Some(f) => format!("{}    ⇒ {}", f.display(), self.text),
            None => self.text.clone(),
        }
    }

    fn has(&self, query: &str) -> bool {
        self.text.to_lowercase().contains(query)
            || self.frame.as_ref().is_some_and(|f| f.id_text().to_lowercase().starts_with(query) || (query.len() > 1 && f.data_text().to_lowercase().contains(query)))
    }
}

#[derive(Default)]
pub struct Trace {
    lines: Vec<Line>,
    query: String,
    /// Lines that have what is looked for, among the first `looked`.
    found: Vec<usize>,
    looked: usize,
}

impl Trace {
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn push(&mut self, line: Line) {
        self.lines.push(line);
        if self.lines.len() > MOST {
            self.lines.drain(..MOST / 5);
            self.look_again();
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.look_again();
    }

    fn look_again(&mut self) {
        self.found.clear();
        self.looked = 0;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn find(&mut self, query: &str) {
        if query != self.query {
            self.query = query.into();
            self.look_again();
        }
    }

    /// The numbers of the lines to show, or none if all are.
    pub fn found(&mut self) -> Option<Vec<usize>> {
        let query = self.query.trim().to_lowercase();
        if query.is_empty() {
            return None;
        }
        for i in self.looked..self.lines.len() {
            if self.lines[i].has(&query) {
                self.found.push(i);
            }
        }
        self.looked = self.lines.len();
        Some(self.found.clone())
    }

    /// Marks the frame that was sent as acknowledged: the oldest of the latest that is not yet. False
    /// if there is none.
    pub fn acknowledge(&mut self, f: &CanFrame) -> bool {
        const LATEST: usize = 300;
        let from = self.lines.len().saturating_sub(LATEST);
        let sent = self.lines[from..].iter_mut().find(|l| l.kind == Kind::Tx && !l.acked && l.frame.as_ref() == Some(f));
        sent.map(|l| l.acked = true).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: u32, data: &[u8]) -> CanFrame {
        CanFrame { id, ext: false, rtr: false, fd: false, brs: false, data: data.to_vec(), ..blank() }
    }

    fn blank() -> CanFrame {
        crate::periodic::TxSpec::default().build(false, false).unwrap()
    }

    fn sent(f: CanFrame) -> Line {
        Line { frame: Some(f), ..Line::new("0".into(), Kind::Tx, String::new()) }
    }

    #[test]
    fn acknowledged_in_the_order_of_sending() {
        let mut t = Trace::default();
        for data in [1, 2, 1] {
            t.push(sent(frame(0x10, &[data])));
        }
        assert!(t.acknowledge(&frame(0x10, &[1])));
        assert_eq!(t.lines().iter().map(|l| l.acked).collect::<Vec<_>>(), [true, false, false]);
        assert!(t.acknowledge(&frame(0x10, &[1])));
        assert!(t.lines()[2].acked);
        assert!(!t.acknowledge(&frame(0x10, &[1])));
        assert!(!t.acknowledge(&frame(0x11, &[2])));
    }

    #[test]
    fn finds_ids_bytes_and_words_also_in_new_lines() {
        let mut t = Trace::default();
        t.push(sent(frame(0x101, &[0xAB])));
        t.push(Line::new("0".into(), Kind::Note, "Adapter is open".into()));
        assert_eq!(t.found(), None);
        t.find("101");
        assert_eq!(t.found(), Some(vec![0]));
        t.push(sent(frame(0x101, &[1])));
        assert_eq!(t.found(), Some(vec![0, 2]));
        t.find("ab");
        assert_eq!(t.found(), Some(vec![0]));
        t.find("OPEN");
        assert_eq!(t.found(), Some(vec![1]));
        t.clear();
        assert_eq!(t.found(), Some(vec![]));
    }

    #[test]
    fn the_oldest_lines_go_first() {
        let mut t = Trace::default();
        t.find("last");
        for i in 0..=MOST {
            t.push(Line::new(i.to_string(), Kind::Text, if i == MOST { "last" } else { "" }.into()));
        }
        assert_eq!(t.lines().len(), MOST + 1 - MOST / 5);
        assert_eq!(t.found(), Some(vec![t.lines().len() - 1]));
    }
}
