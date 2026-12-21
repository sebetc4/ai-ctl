//! The endpoints of a model's own server, llama-server's or Basalt's,
//! reached through the gateway's `/upstream/<model>/` passthrough over the
//! HTTP/1.0 client of [`super::http`]: the context size from `/props`, the
//! chat template from `/apply-template`, the tokenizer from `/tokenize` and
//! `/detokenize`, the counters of speculative decoding from `/metrics`, and
//! Basalt's parked conversations emptied by `/v1/cache/clear`.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;

use super::api_key::KeyFile;
use super::chat_api::messages_json;
use super::http;
use crate::application::ports::ModelServer;
use crate::domain::bench::{Drafts, Message, SpecCounters};

/// The longest wait for an answer: llama-swap loads the model before it
/// passes the first request on, within its 120 s health check.
const TIMEOUT: Duration = Duration::from_secs(300);

/// A model's own server, through llama-swap on the loopback.
pub struct UpstreamApi {
    key: KeyFile,
}

impl UpstreamApi {
    pub fn new(key: KeyFile) -> Self {
        Self { key }
    }

    /// Sends `method` to `endpoint` of `model`'s server, with `json` as its
    /// body, and returns the body of a 200 response.
    fn call(
        &self,
        listen: SocketAddr,
        model: &str,
        method: &str,
        endpoint: &str,
        json: Option<&[u8]>,
    ) -> Result<Vec<u8>> {
        let path = format!("/upstream/{model}/{endpoint}");
        let key = self.key.read()?;
        http::request_ok(listen, method, &path, json, TIMEOUT, key.as_deref())
    }

    /// Posts `body` as JSON to `endpoint` of `model`'s server.
    fn post(
        &self,
        listen: SocketAddr,
        model: &str,
        endpoint: &str,
        body: serde_json::Value,
    ) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(&body).context("cannot write the request")?;
        self.call(listen, model, "POST", endpoint, Some(&bytes))
    }
}

impl ModelServer for UpstreamApi {
    fn context_size(&self, listen: SocketAddr, model: &str) -> Result<u32> {
        parse_context_size(&self.call(listen, model, "GET", "props", None)?)
            .with_context(|| format!("GET http://{listen}/upstream/{model}/props"))
    }

    fn template(&self, listen: SocketAddr, model: &str, messages: &[Message]) -> Result<String> {
        let body = json!({"messages": messages_json(messages)});
        parse_template(&self.post(listen, model, "apply-template", body)?)
            .with_context(|| format!("POST http://{listen}/upstream/{model}/apply-template"))
    }

    fn tokens(&self, listen: SocketAddr, model: &str, text: &str) -> Result<Vec<u32>> {
        let body = json!({"content": text});
        parse_tokens(&self.post(listen, model, "tokenize", body)?)
            .with_context(|| format!("POST http://{listen}/upstream/{model}/tokenize"))
    }

    fn text(&self, listen: SocketAddr, model: &str, tokens: &[u32]) -> Result<String> {
        let body = json!({"tokens": tokens});
        parse_text(&self.post(listen, model, "detokenize", body)?)
            .with_context(|| format!("POST http://{listen}/upstream/{model}/detokenize"))
    }

    /// Basalt answers its metrics in JSON unless they are asked in
    /// Prometheus's format, which llama-server always gives.
    fn spec_counters(&self, listen: SocketAddr, model: &str) -> Result<SpecCounters> {
        let endpoint = "metrics?format=prometheus";
        let body = self.call(listen, model, "GET", endpoint, None)?;
        parse_spec_counters(&String::from_utf8_lossy(&body))
            .with_context(|| format!("GET http://{listen}/upstream/{model}/{endpoint}"))
    }

    fn clear_cache(&self, listen: SocketAddr, model: &str) -> Result<()> {
        self.post(listen, model, "v1/cache/clear", json!({}))?;
        Ok(())
    }
}

/// The `n_ctx` of a `/props` body.
fn parse_context_size(body: &[u8]) -> Result<u32> {
    #[derive(Deserialize)]
    struct Props {
        default_generation_settings: Settings,
    }
    #[derive(Deserialize)]
    struct Settings {
        n_ctx: u32,
    }
    let props: Props =
        serde_json::from_slice(body).context("the server's properties are malformed")?;
    Ok(props.default_generation_settings.n_ctx)
}

/// The prompt of an `/apply-template` body.
fn parse_template(body: &[u8]) -> Result<String> {
    #[derive(Deserialize)]
    struct Template {
        prompt: String,
    }
    let template: Template =
        serde_json::from_slice(body).context("the templated prompt is malformed")?;
    Ok(template.prompt)
}

/// The ids a `/tokenize` body lists.
fn parse_tokens(body: &[u8]) -> Result<Vec<u32>> {
    #[derive(Deserialize)]
    struct Tokens {
        tokens: Vec<u32>,
    }
    let tokens: Tokens = serde_json::from_slice(body).context("the tokens are malformed")?;
    Ok(tokens.tokens)
}

/// The text of a `/detokenize` body.
fn parse_text(body: &[u8]) -> Result<String> {
    #[derive(Deserialize)]
    struct Text {
        content: String,
    }
    let text: Text = serde_json::from_slice(body).context("the text of the tokens is malformed")?;
    Ok(text.content)
}

/// How one server names the counters of speculative decoding in its
/// `/metrics`, in Prometheus's text format: one `name{labels} value` line
/// each, those of each draft position labelled with it, absent before a
/// first draft.
struct SpecNames {
    drafted: &'static str,
    accepted: &'static str,
    steps: Steps,
    /// The tokens accepted at each draft position.
    accepted_at: &'static str,
    /// The label of a draft's first position.
    first: usize,
}

/// Where a server counts the draft steps.
enum Steps {
    /// A counter of its own.
    Total(&'static str),
    /// The tokens offered at each draft position, every step offering its
    /// first.
    OfferedAt(&'static str),
}

const LLAMA_SERVER: SpecNames = SpecNames {
    drafted: "llamacpp:spec_decode_num_draft_tokens_total",
    accepted: "llamacpp:spec_decode_num_accepted_tokens_total",
    steps: Steps::Total("llamacpp:spec_decode_num_drafts_total"),
    accepted_at: "llamacpp:spec_decode_num_accepted_tokens_per_pos_total",
    first: 0,
};

const BASALT: SpecNames = SpecNames {
    drafted: "basalt_draft_tokens_total",
    accepted: "basalt_draft_tokens_accepted_total",
    steps: Steps::OfferedAt("basalt_draft_position_offered_total"),
    accepted_at: "basalt_draft_position_accepted_total",
    first: 1,
};

impl SpecNames {
    /// The counters under these names in `text`; `None` when it lacks one.
    fn read(&self, text: &str) -> Result<Option<SpecCounters>> {
        let (mut drafted, mut accepted) = (None, None);
        let mut steps = match self.steps {
            Steps::Total(_) => None,
            // No position is listed before a first draft.
            Steps::OfferedAt(_) => Some(0),
        };
        let mut accepted_at = BTreeMap::new();
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let Some((series, value)) = line.rsplit_once(' ') else {
                continue;
            };
            let (name, labels) = series.split_once('{').unwrap_or((series, ""));
            let malformed = || format!("malformed metric {line:?}");
            let counter = || counter(value).with_context(malformed);
            let position = || self.position(labels).with_context(malformed);
            match self.steps {
                Steps::Total(total) if name == total => steps = Some(counter()?),
                Steps::OfferedAt(offered) if name == offered => {
                    if position()? == 0 {
                        steps = Some(counter()?);
                    }
                }
                _ if name == self.drafted => drafted = Some(counter()?),
                _ if name == self.accepted => accepted = Some(counter()?),
                _ if name == self.accepted_at => {
                    accepted_at.insert(position()?, counter()?);
                }
                _ => {}
            }
        }
        let (Some(proposed), Some(accepted), Some(steps)) = (drafted, accepted, steps) else {
            return Ok(None);
        };
        let positions = accepted_at.keys().next_back().map_or(0, |last| last + 1);
        Ok(Some(SpecCounters {
            drafts: Drafts { proposed, accepted },
            steps,
            accepted_at: (0..positions)
                .map(|position| accepted_at.get(&position).copied().unwrap_or(0))
                .collect(),
        }))
    }

    /// The draft position, from 0, that a series' `labels` give, such as
    /// `model_name="m",position="1"}`.
    fn position(&self, labels: &str) -> Option<usize> {
        labels
            .strip_suffix('}')?
            .split(',')
            .find_map(|label| label.strip_prefix("position=\""))?
            .strip_suffix('"')?
            .parse::<usize>()
            .ok()?
            .checked_sub(self.first)
    }
}

/// The counters of speculative decoding in a `/metrics` body, under
/// llama-server's names or Basalt's.
fn parse_spec_counters(text: &str) -> Result<SpecCounters> {
    let found = [LLAMA_SERVER, BASALT]
        .iter()
        .find_map(|names| names.read(text).transpose());
    found.context("the server's metrics hold no counter of speculative decoding")?
}

/// A counter's value: an integer, which llama-server may write in
/// scientific notation from a million on (`1.23457e+06`).
fn counter(text: &str) -> Result<u64> {
    let value: f64 = text.parse()?;
    ensure!(value.is_finite() && value >= 0.0, "not a count");
    Ok(value.round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::http::{parse, serve};

    /// Fixtures of the 27B's server at `b11538`, read through llama-swap.
    const PROPS: &[u8] = include_bytes!("../../tests/fixtures/llama-server-b11538-props.http");
    /// The template of a system message, `Session x.`, and a user message,
    /// `Hello`.
    const TEMPLATE: &[u8] =
        include_bytes!("../../tests/fixtures/llama-server-b11538-apply-template.http");
    const BASALT_PROPS: &[u8] = include_bytes!("../../tests/fixtures/basalt-0.10.0-props.http");
    /// The template of a user message, `hi`.
    const BASALT_TEMPLATE: &[u8] =
        include_bytes!("../../tests/fixtures/basalt-0.10.0-apply-template.http");
    /// `<|im_start|>user\nHello<|im_end|>`, special tokens parsed.
    const TOKENS: &[u8] = include_bytes!("../../tests/fixtures/llama-server-b11538-tokenize.http");
    /// After a bench run of one repetition, MTP drafting two tokens.
    const METRICS: &[u8] = include_bytes!("../../tests/fixtures/llama-server-b11538-metrics.http");
    /// The text of the tokens of `fn main() { println!("héllo — ×"); }`,
    /// on llama.cpp v1.2.0 and on Basalt.
    const TEXT: &[u8] = include_bytes!("../../tests/fixtures/llama-server-v1.2.0-detokenize.http");
    const BASALT_TEXT: &[u8] = include_bytes!("../../tests/fixtures/basalt-0.10.0-detokenize.http");
    /// Basalt's `Hello world`, and its metrics after two requests, drafts of
    /// up to seven tokens.
    const BASALT_TOKENS: &[u8] = include_bytes!("../../tests/fixtures/basalt-0.10.0-tokenize.http");
    const BASALT_METRICS: &[u8] = include_bytes!("../../tests/fixtures/basalt-0.10.0-metrics.http");
    const BASALT_CACHE_CLEAR: &[u8] =
        include_bytes!("../../tests/fixtures/basalt-0.10.0-cache-clear.http");
    /// The ids both engines cut `fn main() { println!("héllo — ×"); }` into.
    const IDS: [u32; 13] = [
        8556, 1822, 363, 313, 13356, 16715, 71, 17951, 379, 1892, 23985, 4876, 333,
    ];

    fn body(response: &[u8]) -> Vec<u8> {
        parse(response).unwrap().body
    }

    #[test]
    fn the_context_size_comes_from_the_properties() {
        assert_eq!(parse_context_size(&body(PROPS)).unwrap(), 98_304);
        assert_eq!(parse_context_size(&body(BASALT_PROPS)).unwrap(), 524_288);
        assert_eq!(
            parse_context_size(b"{\"n_ctx\":4096}")
                .unwrap_err()
                .to_string(),
            "the server's properties are malformed"
        );
    }

    #[test]
    fn the_template_gives_the_prompt_ready_for_the_reply() {
        assert_eq!(
            parse_template(&body(TEMPLATE)).unwrap(),
            "<|im_start|>system\nSession x.<|im_end|>\n<|im_start|>user\nHello<|im_end|>\n\
             <|im_start|>assistant\n<think>\n"
        );
        assert_eq!(
            parse_template(&body(BASALT_TEMPLATE)).unwrap(),
            "<|im_start|>system\nReasoning effort is set to high.<|im_end|>\n<|im_start|>user\n\
             hi<|im_end|>\n<|im_start|>assistant\n<think>"
        );
    }

    #[test]
    fn the_tokens_are_their_ids_on_both_engines() {
        assert_eq!(
            parse_tokens(&body(TOKENS)).unwrap(),
            [248045, 846, 198, 9419, 248046]
        );
        assert_eq!(parse_tokens(&body(BASALT_TOKENS)).unwrap(), [9419, 1814]);
        assert_eq!(
            parse_tokens(b"{\"tokens\":[{\"id\":1}]}")
                .unwrap_err()
                .to_string(),
            "the tokens are malformed"
        );
    }

    #[test]
    fn the_text_of_tokens_is_the_servers_on_both_engines() {
        for fixture in [TEXT, BASALT_TEXT] {
            assert_eq!(
                parse_text(&body(fixture)).unwrap(),
                "fn main() { println!(\"héllo — ×\"); }"
            );
        }
        assert_eq!(
            parse_text(b"{\"text\":\"x\"}").unwrap_err().to_string(),
            "the text of the tokens is malformed"
        );
    }

    #[test]
    fn the_counters_of_basalt_are_read_by_its_own_names() {
        let counters =
            parse_spec_counters(&String::from_utf8(body(BASALT_METRICS)).unwrap()).unwrap();
        assert_eq!(
            counters,
            SpecCounters {
                drafts: Drafts {
                    proposed: 67,
                    accepted: 51
                },
                steps: 10,
                accepted_at: vec![10, 10, 8, 7, 7, 5, 4],
            }
        );
    }

    #[test]
    fn basalts_positions_count_from_one() {
        let text = "\
basalt_draft_tokens_total{model_name=\"m\"} 9
basalt_draft_tokens_accepted_total{model_name=\"m\"} 5
basalt_draft_position_offered_total{model_name=\"m\",position=\"1\"} 4
basalt_draft_position_offered_total{model_name=\"m\",position=\"2\"} 3
basalt_draft_position_accepted_total{model_name=\"m\",position=\"1\"} 3
basalt_draft_position_accepted_total{model_name=\"m\",position=\"3\"} 2
";
        assert_eq!(
            parse_spec_counters(text).unwrap(),
            SpecCounters {
                drafts: Drafts {
                    proposed: 9,
                    accepted: 5
                },
                steps: 4,
                accepted_at: vec![3, 0, 2],
            }
        );
        for line in [
            "basalt_draft_position_offered_total{model_name=\"m\",position=\"0\"} 1",
            "basalt_draft_position_accepted_total{model_name=\"m\"} 1",
        ] {
            assert_eq!(
                parse_spec_counters(line).unwrap_err().to_string(),
                format!("malformed metric {line:?}")
            );
        }
    }

    #[test]
    fn basalts_counters_before_a_first_draft_are_zero() {
        let text = "\
basalt_draft_tokens_total{model_name=\"m\"} 0
basalt_draft_tokens_accepted_total{model_name=\"m\"} 0
";
        let counters = parse_spec_counters(text).map_err(|err| err.to_string());
        assert_eq!(counters, Ok(SpecCounters::default()));
    }

    #[test]
    fn the_counters_of_a_real_server_are_read() {
        let counters = parse_spec_counters(&String::from_utf8(body(METRICS)).unwrap()).unwrap();
        assert_eq!(
            counters,
            SpecCounters {
                drafts: Drafts {
                    proposed: 7_669,
                    accepted: 6_883
                },
                steps: 3_838,
                accepted_at: vec![3_573, 3_310],
            }
        );
    }

    /// The API, with no key file.
    fn api() -> UpstreamApi {
        UpstreamApi::new(KeyFile::new("/nonexistent/api-key".into()))
    }

    #[test]
    fn a_call_sends_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let api = UpstreamApi::new(KeyFile::written(dir.path(), "k-test"));
        let (addr, server) = serve(METRICS);
        api.spec_counters(addr, "qwen3.8-27b").unwrap();
        assert!(
            server
                .join()
                .unwrap()
                .contains("\r\nAuthorization: Bearer k-test\r\n")
        );
    }

    #[test]
    fn metrics_are_read_through_the_models_upstream() {
        let (addr, server) = serve(METRICS);
        let counters = api().spec_counters(addr, "qwen3.8-27b").unwrap();
        assert_eq!(counters.steps, 3_838);
        let request = server.join().unwrap();
        assert!(
            request.starts_with("GET /upstream/qwen3.8-27b/metrics?format=prometheus HTTP/1.0\r\n")
        );
    }

    #[test]
    fn the_counters_of_speculative_decoding_are_read_from_the_metrics() {
        let text = "\
# HELP llamacpp:tokens_predicted_total Number of generation tokens processed
# TYPE llamacpp:tokens_predicted_total counter
llamacpp:tokens_predicted_total 1.23457e+06
llamacpp:spec_decode_num_draft_tokens_total 1.08e+06
llamacpp:spec_decode_num_accepted_tokens_total 812345
llamacpp:spec_decode_num_drafts_total 360000
llamacpp:predicted_tokens_seconds nan
# TYPE llamacpp:spec_decode_num_accepted_tokens_per_pos_total counter
llamacpp:spec_decode_num_accepted_tokens_per_pos_total{position=\"0\"} 320000
llamacpp:spec_decode_num_accepted_tokens_per_pos_total{position=\"2\"} 212345
";
        assert_eq!(
            parse_spec_counters(text).unwrap(),
            SpecCounters {
                drafts: Drafts {
                    proposed: 1_080_000,
                    accepted: 812_345
                },
                steps: 360_000,
                accepted_at: vec![320_000, 0, 212_345],
            }
        );
    }

    #[test]
    fn metrics_without_speculative_counters_or_with_bad_values_are_refused() {
        assert_eq!(
            parse_spec_counters("llamacpp:prompt_tokens_total 10\n")
                .unwrap_err()
                .to_string(),
            "the server's metrics hold no counter of speculative decoding"
        );
        for line in [
            "llamacpp:spec_decode_num_drafts_total -1",
            "llamacpp:spec_decode_num_drafts_total many",
            "llamacpp:spec_decode_num_accepted_tokens_per_pos_total{pos=\"0\"} 1",
        ] {
            assert_eq!(
                parse_spec_counters(line).unwrap_err().to_string(),
                format!("malformed metric {line:?}")
            );
        }
    }

    #[test]
    fn a_call_goes_to_the_models_upstream() {
        let (addr, server) = serve(TEMPLATE);
        let prompt = api()
            .template(
                addr,
                "qwen3.8-27b",
                &[Message::system("Session x."), Message::user("Hello")],
            )
            .unwrap();
        assert!(prompt.ends_with("<think>\n"));
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /upstream/qwen3.8-27b/apply-template HTTP/1.0\r\n"));
        assert!(request.ends_with(
            r#"{"messages":[{"content":"Session x.","role":"system"},{"content":"Hello","role":"user"}]}"#
        ));
    }

    #[test]
    fn the_tokenizer_cuts_a_text_into_ids_and_gives_their_text_back() {
        let (addr, server) = serve(TOKENS);
        let prompt = "<|im_start|>user\nHello<|im_end|>";
        assert_eq!(api().tokens(addr, "qwen3.8-27b", prompt).unwrap().len(), 5);
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /upstream/qwen3.8-27b/tokenize HTTP/1.0\r\n"));
        assert!(
            request.ends_with(r#"{"content":"<|im_start|>user\nHello<|im_end|>"}"#),
            "{request}"
        );

        let (addr, server) = serve(TEXT);
        let text = api().text(addr, "qwen3.8-27b", &IDS).unwrap();
        assert_eq!(text, "fn main() { println!(\"héllo — ×\"); }");
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /upstream/qwen3.8-27b/detokenize HTTP/1.0\r\n"));
        assert!(
            request.ends_with(
                r#"{"tokens":[8556,1822,363,313,13356,16715,71,17951,379,1892,23985,4876,333]}"#
            ),
            "{request}"
        );
    }

    #[test]
    fn basalts_parked_conversations_are_cleared_through_the_models_upstream() {
        let (addr, server) = serve(BASALT_CACHE_CLEAR);
        api().clear_cache(addr, "qwen3.8-27b-basalt").unwrap();
        let request = server.join().unwrap();
        assert!(
            request.starts_with("POST /upstream/qwen3.8-27b-basalt/v1/cache/clear HTTP/1.0\r\n")
        );
        assert!(request.ends_with("\r\n\r\n{}"), "{request}");
    }

    #[test]
    fn an_error_answer_names_the_endpoint() {
        let (addr, server) = serve(include_bytes!(
            "../../tests/fixtures/llama-swap-270-upstream-props-unknown-model.http"
        ));
        let error = api().context_size(addr, "nope").unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("GET http://{addr}/upstream/nope/props answered 404: model not found")
        );
        server.join().unwrap();
    }
}
