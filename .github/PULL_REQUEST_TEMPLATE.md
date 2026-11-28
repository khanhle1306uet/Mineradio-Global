## Summary

<!-- Briefly describe what this PR changes and why. -->

## Related Issue

<!-- Link any related issue, e.g. Fixes #123 -->

## Type of Change

- [ ] Bug fix (non-breaking change fixing an issue)
- [ ] New feature / Visual preset / UX improvement
- [ ] New or updated music / radio provider (`*-api.js`)
- [ ] Localization (`public/locales/*.json` or `docs/i18n/*`)
- [ ] Performance / GPU tiering optimization
- [ ] Security hardening
- [ ] Documentation / CI / Repo hygiene

## Testing & Verification Checklist

- [ ] `node scripts/quick-check.js` passes cleanly
- [ ] Relevant `node --test tests/*.test.js` suites pass after the final edit
- [ ] If touching UI strings or locales: 100% key/phrase parity verified across `en`, `vi`, `ja`, `ko`, `zh`, `es` and `tests/vietnamese-localization-audit.test.js` passes (zero accidental CJK in app code)
- [ ] If touching providers: URL validation (`http`/`https`), `AbortSignal.timeout`, and normalized track contract verified
- [ ] If touching UI or performance: screenshots or before/after FPS notes attached below
- [ ] Confirmed no `.cookie`, `.spotify-*.json`, tokens, or build artifacts (`dist/`) are committed

## Screenshots / Benchmarks (if applicable)

<!-- Attach screenshots or FPS measurements here. -->
