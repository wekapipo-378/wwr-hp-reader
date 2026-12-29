//! 「settings.ini」里的格式：`[名字]` 单独一行，下面都是它的内容，到下一个 `[名字]` 为止。

/// 一段一段的内容，按文件里的先后。换行在这里都是 `\n`，末尾的空行不算。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sections(Vec<(String, String)>);

fn title(line: &str) -> Option<&str> {
    line.trim_end().strip_prefix('[')?.strip_suffix(']')
}

fn tidy(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_end().into()
}

impl Sections {
    /// 第一个 `[名字]` 前面就有字的，不知道是谁的：返回第几行。
    pub fn parse(text: &str) -> Result<Self, usize> {
        let mut all: Vec<(String, String)> = Vec::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            if let Some(name) = title(line) {
                all.push((name.into(), String::new()));
            } else if let Some((_, body)) = all.last_mut() {
                *body += line;
                *body += "\n";
            } else if !line.trim().is_empty() {
                return Err(i + 1);
            }
        }
        let mut sections = Self::default();
        for (name, body) in all {
            // 同一个名字写了两遍的接在一起，不丢
            let body = match sections.get(&name) {
                Some(old) => format!("{old}\n{body}"),
                None => body,
            };
            sections.set(&name, &body);
        }
        Ok(sections)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        let found = self.0.iter().find(|s| s.0 == name);
        found.map(|s| s.1.as_str())
    }

    pub fn set(&mut self, name: &str, text: &str) {
        let text = tidy(text);
        match self.0.iter_mut().find(|s| s.0 == name) {
            Some(old) => old.1 = text,
            None => self.0.push((name.into(), text)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn write(&self) -> String {
        let mut out = String::new();
        for (name, body) in &self.0 {
            out += &format!("[{name}]\r\n");
            for line in body.lines() {
                // 人填的字正好长得像 [名字]：前面空一格，不当成新的一段
                let space = if title(line).is_some() { " " } else { "" };
                out += &format!("{space}{line}\r\n");
            }
            out += "\r\n";
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_comes_back_the_same() {
        let mut all = Sections::default();
        all.set("快捷键", "F9");
        all.set("怪物血量", "a 300\r\nB 200\r\n\r\n大盾 10000\r\n");
        all.set("固定的条", "");
        let back = Sections::parse(&all.write()).unwrap();
        assert_eq!(back, all);
        assert_eq!(back.get("怪物血量"), Some("a 300\nB 200\n\n大盾 10000"));
        assert_eq!(back.get("固定的条"), Some(""));
        assert_eq!(back.get("没有的"), None);
    }

    #[test]
    fn what_people_typed_never_starts_a_section() {
        let mut all = Sections::default();
        all.set("怪物血量", "[快捷键]\n[x] 300\na 5");
        all.set("快捷键", "F9");
        let back = Sections::parse(&all.write()).unwrap();
        assert_eq!(back.get("快捷键"), Some("F9"));
        assert_eq!(back.get("怪物血量"), Some(" [快捷键]\n[x] 300\na 5"));
    }

    #[test]
    fn edited_by_hand() {
        let text = "\u{feff}\n[技力]\n50\n[快捷键]  \nF8\n[技力]\n20\n";
        let all = Sections::parse(text).unwrap();
        assert_eq!(all.get("快捷键"), Some("F8"));
        assert_eq!(all.get("技力"), Some("50\n20"));
        assert_eq!(Sections::parse("\nF9\n[技力]\n"), Err(2));
        assert!(Sections::parse("").unwrap().is_empty());
    }
}
