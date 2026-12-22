// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c: **the `GetViewTags` answer**, kept out of the server's trait impl so it can be tested without building a node.
//
// A wallet scans by testing a 1-byte view tag per output (D-17). ⚠️ Corrected by Story 22.6 (2026-11-28): the "~96 MB
// a day instead of ~7.6 GB" once claimed here (`docs/design.md` §9, as then derived) is history; since Story 16.9 the
// wallet fetches every ciphertext of every scanned block that has one, so the tag saves it no download. **I-10: one
// request cannot cost O(chain).** The range has a
// named maximum (`tari_core::chain_storage::notes::MAX_VIEW_TAG_RANGE`) and a request over it is refused with
// `out_of_range` and the maximum in the message, never silently truncated, so a scanner learns it must ask in pieces and an
// attacker learns nothing about the tree. A node whose note model is off has no source and answers `failed_precondition`.
use minotari_app_grpc::tari_rpc;
use tari_core::{
    agc_service::{ViewTagError, ViewTagSource},
    chain_storage::notes::MAX_VIEW_TAG_RANGE,
};
use tonic::Status;

/// The answer to one `GetViewTags` request.
pub fn respond(
    source: Option<&dyn ViewTagSource>,
    start: u64,
    end: u64,
) -> Result<tari_rpc::GetViewTagsResponse, Status> {
    let source = source.ok_or_else(|| {
        Status::failed_precondition("this node serves no view tags: the AGC note model is not active on this network")
    })?;
    if end < start {
        return Err(Status::invalid_argument(format!("the range is inverted: end {end} is below start {start}")));
    }
    // The cap is checked here too, first and by arithmetic alone, so a refusal never depends on the source being reachable.
    let requested = end.saturating_sub(start);
    if requested > MAX_VIEW_TAG_RANGE {
        return Err(Status::out_of_range(format!(
            "the range is {requested} outputs, over the {MAX_VIEW_TAG_RANGE} a single request may span: ask again in pieces"
        )));
    }
    match source.view_tags(start, end) {
        Ok(tags) => Ok(tari_rpc::GetViewTagsResponse {
            start: tags.start,
            tags: tags.tags,
            next_index: tags.next_index,
            max_range: MAX_VIEW_TAG_RANGE,
        }),
        Err(ViewTagError::RangeTooLarge { requested, max }) => Err(Status::out_of_range(format!(
            "the range is {requested} outputs, over the {max} a single request may span: ask again in pieces"
        ))),
        Err(ViewTagError::NotServed) => Err(Status::failed_precondition("this node serves no view tags")),
        Err(ViewTagError::Tree(e)) => Err(Status::internal(format!("the note tree could not answer: {e}"))),
    }
}

#[cfg(test)]
mod tests {
    use tari_core::agc_service::ViewTags;

    use super::*;

    /// A chain of `n` outputs whose view tag is `index % 251`.
    struct Chain(u64);

    impl ViewTagSource for Chain {
        fn view_tags(&self, start: u64, end: u64) -> Result<ViewTags, ViewTagError> {
            let end = end.min(self.0);
            let tags = (start..end.max(start)).map(|i| (i % 251) as u8).collect();
            Ok(ViewTags { start, tags, next_index: self.0 })
        }
    }

    #[test]
    fn a_range_within_the_cap_returns_one_byte_per_output() {
        let chain = Chain(1_000);
        let r = respond(Some(&chain), 10, 14).unwrap();
        assert_eq!((r.start, r.tags.as_slice(), r.next_index, r.max_range), (10, &[10u8, 11, 12, 13][..], 1_000, MAX_VIEW_TAG_RANGE));
        let past = respond(Some(&chain), 990, 5_000).unwrap();
        assert_eq!(past.tags.len(), 10, "clamped to where the chain ends");
    }

    #[test]
    fn a_range_over_the_cap_is_refused_with_its_own_status_and_never_truncated() {
        let chain = Chain(1_000);
        for (start, end) in [(0, u64::MAX), (5, 5 + MAX_VIEW_TAG_RANGE + 1)] {
            let e = respond(Some(&chain), start, end).unwrap_err();
            assert_eq!(e.code(), tonic::Code::OutOfRange, "({start}, {end})");
            assert!(e.message().contains(&MAX_VIEW_TAG_RANGE.to_string()));
        }
        assert!(respond(Some(&chain), 0, MAX_VIEW_TAG_RANGE).is_ok(), "exactly the cap is served");
    }

    #[test]
    fn an_inverted_range_is_an_invalid_argument_and_not_an_empty_answer() {
        let chain = Chain(1_000);
        let e = respond(Some(&chain), 10, 9).unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument);
        assert!(respond(Some(&chain), 10, 10).unwrap().tags.is_empty(), "an empty range is fine");
    }

    #[test]
    fn a_node_without_the_note_model_serves_nothing() {
        let e = respond(None, 0, 10).unwrap_err();
        assert_eq!(e.code(), tonic::Code::FailedPrecondition);
    }
}
