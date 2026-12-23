# Changelog

Notable changes to AggoraCoin. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). There has been no release yet.

Mark each entry with its area. Changes to consensus rules are listed first, with their AIP number.

## [Unreleased]

### Added
- The public repository, exported from the project's development repository at commit `b112ac868ad5594b37e4785ff712760ac039ea25`. Earlier history is summarised in [`archive/history.md`](archive/history.md).
- Node: the alert `other_history`. A peer holds a chain that parts from ours deeper than this node can follow, while the node still reads `healthy` (DW-632). It changes no rule of the chain.
