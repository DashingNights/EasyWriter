//! The people a comment names: a member's id and a mention's place in a comment held as plain text, shared by every engine that
//! stores comments.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

/// A member of an organisation: the account's id (auth.users.id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MemberId(pub Uuid);

/// A mention in a comment held as plain text: bytes start..start + len of the text read "@Name".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub start: u32,
    pub len: u32,
    /// None: someone a file names whom Super does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<MemberId>,
}

impl Mention {
    /// The bytes of the text it covers; None when they overflow an address.
    fn range(&self) -> Option<(usize, usize)> {
        let start = usize::try_from(self.start).ok()?;
        Some((start, start.checked_add(usize::try_from(self.len).ok()?)?))
    }
}

/// The most mentions one comment keeps, the server's cap on the people one call names.
pub const MAX_MENTIONS: usize = 50;

/// The mentions of `mentions` that fit `text`, in order: each whose range lies inside the text, starts and ends on character
/// boundaries, starts with "@" and starts at or after the end of the one kept before it, `MAX_MENTIONS` at most.
pub fn fitting(text: &str, mentions: Vec<Mention>) -> Vec<Mention> {
    let mut kept: Vec<Mention> = Vec::new();
    let mut free_from = 0;
    for mention in mentions {
        if kept.len() == MAX_MENTIONS {
            break;
        }
        let Some((start, end)) = mention.range() else {
            continue;
        };
        if start >= free_from
            && text
                .get(start..end)
                .is_some_and(|said| said.starts_with('@'))
        {
            free_from = end;
            kept.push(mention);
        }
    }
    kept
}

/// A plain-text store's side of a comment's `paras` (`[[{"text", "user"?, marks?}]]`): the text, paragraphs joined with "\n", and
/// a mention over the text of each run whose `user` is a member's id. Marks are dropped, and a `user` that is no id reads as plain
/// text. Err names what was not `paras`.
pub fn from_paras(paras: &Value) -> Result<(String, Vec<Mention>), String> {
    let lines = paras.as_array().ok_or("the paragraphs are not a list")?;
    let mut text = String::new();
    let mut mentions = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            text.push('\n');
        }
        let runs = line
            .as_array()
            .ok_or_else(|| format!("paragraph {n} is not a list of runs"))?;
        for run in runs {
            let piece = run
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("a run of paragraph {n} has no text"))?;
            let user = run
                .get("user")
                .and_then(Value::as_str)
                .and_then(|id| Uuid::parse_str(id).ok());
            if let Some(user) = user {
                let too_long = |_| "the text is longer than 4 GiB".to_owned();
                mentions.push(Mention {
                    start: u32::try_from(text.len()).map_err(too_long)?,
                    len: u32::try_from(piece.len()).map_err(too_long)?,
                    user: Some(MemberId(user)),
                });
            }
            text.push_str(piece);
        }
    }
    let mentions = fitting(&text, mentions);
    Ok((text, mentions))
}

/// `from_paras`'s inverse: a paragraph a line, a run a stretch, a mention of a member one run `{"text", "user"}` with the id as
/// lower-case hyphenated text, and a mention of nobody Super knows plain text. A mention that does not fit the text, or crosses
/// a line, is plain text too.
pub fn to_paras(text: &str, mentions: &[Mention]) -> Value {
    let named: Vec<(usize, usize, MemberId)> = fitting(text, mentions.to_vec())
        .iter()
        .filter_map(|mention| {
            let (start, end) = mention.range()?;
            let user = mention.user?;
            (!text[start..end].contains('\n')).then_some((start, end, user))
        })
        .collect();
    let run = |piece: &str, user: Option<MemberId>| {
        let mut run = Map::new();
        run.insert("text".to_owned(), Value::from(piece));
        if let Some(user) = user {
            run.insert("user".to_owned(), Value::from(user.0.to_string()));
        }
        Value::Object(run)
    };
    let mut paras = Vec::new();
    let mut line_start = 0;
    for line in text.split('\n') {
        let line_end = line_start + line.len();
        let mut runs = Vec::new();
        let mut from = line_start;
        for &(start, end, user) in named
            .iter()
            .filter(|(start, _, _)| (line_start..line_end).contains(start))
        {
            if start > from {
                runs.push(run(&text[from..start], None));
            }
            runs.push(run(&text[start..end], Some(user)));
            from = end;
        }
        if line_end > from {
            runs.push(run(&text[from..line_end], None));
        }
        paras.push(Value::Array(runs));
        line_start = line_end + 1;
    }
    Value::Array(paras)
}

/// What a post command answers in value.mentioned: the thread's and the comment's references and each member its text names,
/// once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mentioned {
    pub thread: String,
    pub comment: String,
    pub users: Vec<MemberId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ANN: &str = "00000000-0000-4000-8000-00000000000a";
    const BO: &str = "00000000-0000-4000-8000-00000000000b";

    fn member(id: &str) -> MemberId {
        MemberId(Uuid::parse_str(id).expect("a uuid"))
    }

    fn at(start: u32, len: u32, user: Option<&str>) -> Mention {
        Mention {
            start,
            len,
            user: user.map(member),
        }
    }

    #[test]
    fn fitting_keeps_the_mentions_that_lie_apart_on_character_boundaries_and_start_with_an_at_sign()
    {
        // "é" is bytes 0..2, so a range from 1 starts inside it.
        let text = "é @Ann and @Bo, @Cy";
        assert_eq!(
            fitting(text, vec![at(1, 2, None), at(3, 4, Some(ANN))]),
            vec![at(3, 4, Some(ANN))],
            "a range that starts inside a character goes"
        );
        assert_eq!(
            fitting(text, vec![at(4, 3, Some(ANN))]),
            Vec::<Mention>::new(),
            "one that does not start with @ goes"
        );
        assert_eq!(
            fitting(
                text,
                vec![at(3, 4, Some(ANN)), at(5, 3, Some(BO)), at(12, 3, Some(BO))]
            ),
            vec![at(3, 4, Some(ANN)), at(12, 3, Some(BO))],
            "one that starts inside the one kept before it goes"
        );
        assert_eq!(
            fitting(text, vec![at(17, 9, None)]),
            Vec::<Mention>::new(),
            "one past the end goes"
        );
        let many = "@".repeat(51);
        let all: Vec<Mention> = (0..51).map(|n| at(n, 1, Some(ANN))).collect();
        assert_eq!(
            fitting(&many, all).len(),
            50,
            "51 mentions keep the first 50"
        );
    }

    #[test]
    fn paras_read_as_the_text_and_its_mentions_and_back() {
        let paras = json!([
            [{ "text": "Hi " }, { "text": "@Ann Lee", "user": ANN }, { "text": ", see", "b": true }],
            [],
            [{ "text": "@Bo", "user": BO }, { "text": " ok" }],
        ]);
        let (text, mentions) = from_paras(&paras).expect("paras");
        assert_eq!(
            text, "Hi @Ann Lee, see\n\n@Bo ok",
            "the runs' texts, a line a paragraph"
        );
        assert_eq!(
            mentions,
            vec![at(3, 8, Some(ANN)), at(18, 3, Some(BO))],
            "a mention over each run with a user"
        );
        assert_eq!(
            to_paras(&text, &mentions),
            json!([
                [{ "text": "Hi " }, { "text": "@Ann Lee", "user": ANN }, { "text": ", see" }],
                [],
                [{ "text": "@Bo", "user": BO }, { "text": " ok" }],
            ]),
            "back as runs, the marks gone"
        );
        assert_eq!(
            from_paras(&to_paras(&text, &mentions)),
            Ok((text, mentions)),
            "a round trip keeps both"
        );
    }

    #[test]
    fn a_user_that_is_no_id_is_plain_text_and_a_mention_of_nobody_known_writes_as_text() {
        let (text, mentions) =
            from_paras(&json!([[{ "text": "@ann", "user": "ann" }, { "text": " hi", "user": 7 }]]))
                .expect("paras");
        assert_eq!(
            (text.as_str(), mentions),
            ("@ann hi", Vec::new()),
            "no mention for a user that is no id"
        );
        assert_eq!(
            to_paras("@Zed", &[at(0, 4, None)]),
            json!([[{ "text": "@Zed" }]]),
            "no user, no user in the run"
        );
    }

    #[test]
    fn what_is_not_paras_says_what_was_wrong() {
        assert_eq!(
            from_paras(&json!("Hi")),
            Err("the paragraphs are not a list".to_owned())
        );
        assert_eq!(
            from_paras(&json!([{ "text": "Hi" }])),
            Err("paragraph 0 is not a list of runs".to_owned())
        );
        assert_eq!(
            from_paras(&json!([[], [{ "b": true }]])),
            Err("a run of paragraph 1 has no text".to_owned())
        );
    }

    #[test]
    fn mentioned_reads_the_post_answers_shape() {
        let read: Mentioned =
            serde_json::from_value(json!({ "thread": "7", "comment": "9", "users": [ANN] }))
                .expect("mentioned");
        assert_eq!(
            read,
            Mentioned {
                thread: "7".to_owned(),
                comment: "9".to_owned(),
                users: vec![member(ANN)]
            }
        );
    }
}
