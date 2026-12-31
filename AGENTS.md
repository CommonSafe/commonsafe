# CommonSafe development guidelines

- Read docs/code-quality.md and docs/local-candidate-review.md before changing code.
- Preserve the existing application boundaries and keep platform-native code narrow.
- For native UI work, follow docs/native-ui-style-guide.md and document cross-platform design deviations.
- Use fictional fixtures only; never access an actual user's vault or credentials.
- Use the pinned toolchain and run the applicable existing lint, build and regression gates.
- Do not hide lint findings, weaken tests, or change publication, signing or deployment settings as part of ordinary implementation.
- Record exact source changes, test evidence and known coverage gaps for independent review.
