use std::borrow::Cow;

#[derive(Clone, Eq, PartialEq)]
pub struct LanServer<'a> {
    port: u16,
    motd: Cow<'a, str>,
}

impl<'a> LanServer<'a> {
    pub fn new(port: u16, motd: Cow<'a, str>) -> LanServer<'a> {
        LanServer { port, motd }
    }

    pub fn parse(data: &'a [u8]) -> Option<LanServer<'a>> {
        fn find(data: &[u8], sequence: &str) -> Option<usize> {
            data.windows(sequence.len()).position(|window| window == sequence.as_bytes())
        }

        fn between<'a>(from: &'a [u8], begin: &str, end: &str) -> Option<&'a str> {
            let begin = find(from, begin)? + begin.len();
            let end = find(&from[begin..], end)?;
            str::from_utf8(&from[begin..end]).ok()
        }

        let motd = between(data, "[MOTD]", "[/MOTD]")?;
        let port: u16 = between(data, "[AD]", "[/AD]")?.parse().ok()?;
        Some(LanServer { port, motd: Cow::Borrowed(motd) })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn motd(&self) -> &str {
        self.motd.as_ref()
    }

    pub fn to_mc(&self) -> Box<[u8]> {
        format!("{}:{}", self.motd, self.port).into_bytes().into_boxed_slice()
    }
}
