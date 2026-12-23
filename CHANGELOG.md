# Changelog

Notable changes to AggoraCoin. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). There has been no release yet.

Mark each entry with its area. Changes to consensus rules are listed first, with their AIP number.

## [Unreleased]

### Added
- The public repository, exported from the project's development repository at commit `b112ac868ad5594b37e4785ff712760ac039ea25`. Earlier history is summarised in [`archive/history.md`](archive/history.md).

### Fixed
- Wallet: a payment that was refused or never answered is let go about an hour later than before (260 blocks after its root is replaced, not 200), so a short reorganisation can no longer mine it after its coin has paid again (DW-1508, D-919).
