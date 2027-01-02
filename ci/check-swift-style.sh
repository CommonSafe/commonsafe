#!/bin/sh
# Fail on any reintroduced violation of the rules that are already clean.
# The separate full strict SwiftLint audit remains required during remediation.
set -eu
cd "$(dirname "$0")/../apple"
swiftlint lint --no-cache --strict --quiet \
    --only-rule closure_parameter_position \
    --only-rule cyclomatic_complexity \
    --only-rule line_length \
    --only-rule inclusive_language \
    --only-rule identifier_name \
    --only-rule large_tuple \
    --only-rule notification_center_detachment \
    --only-rule optional_data_string_conversion \
    --only-rule statement_position \
    --only-rule trailing_comma \
    --only-rule vertical_whitespace \
    App Tests
# Test files all meet the configured size threshold; app files still have debt.
swiftlint lint --no-cache --strict --quiet --only-rule file_length Tests
# The ordinary vault view, entry presentation and session now meet both size rules.
swiftlint lint --no-cache --strict --quiet --only-rule file_length --only-rule type_body_length \
    App/CommonsafeApp.swift App/VaultView.swift App/VaultEntryDetails.swift App/VaultSession.swift \
    App/DesktopWorkspaceLayout.swift App/DesktopPalette.swift
# These fixture workflows now fit the normal function-length limit.
swiftlint lint --no-cache --strict --quiet --only-rule function_body_length \
    Tests/CreatedBatchImportHeadless.swift Tests/CreatedEmailHeadless.swift \
    Tests/CreatedLibraryHeadless.swift Tests/CreatedMergeHeadless.swift \
    Tests/CreatedOrganizationHeadless.swift Tests/CreatedVaultHeadless.swift \
    Tests/CreatedFieldsHeadless.swift Tests/CreatedHistoryHeadless.swift \
    Tests/CreatedImportHeadless.swift Tests/CreatedRecoveryHeadless.swift
# Keep UI test discovery and its workflow helpers within the same size rules.
swiftlint lint --no-cache --strict --quiet --only-rule function_body_length --only-rule type_body_length \
    Tests/VaultSmoke.swift Tests/CreatedVaultMobileSmoke.swift \
    Tests/OrdinaryRegistrationSmoke.swift Tests/OrdinaryRegistrationMobileSmoke.swift
# The isolated experimental panels and fixture presentation fit both size limits.
swiftlint lint --no-cache --strict --quiet --only-rule file_length --only-rule type_body_length \
    App/CreatedVaultView.swift App/CreatedVaultEntryFields.swift App/CreatedVaultLocalReviews.swift \
    App/CreatedVaultImportPanel.swift App/CreatedVaultMergePanel.swift \
    App/SyntheticFixtureModel.swift App/SyntheticEditorView.swift
# Enforce the size limits for the independent field values and attachment intake.
swiftlint lint --no-cache --strict --quiet --only-rule file_length --only-rule type_body_length \
    --only-rule function_body_length App/CreatedVaultFields.swift App/CreatedAttachmentImports.swift \
    Tests/AttachmentIntakeHeadless.swift
# Review rows and decisions are independent of the vault and native handles.
swiftlint lint --no-cache --strict --quiet --only-rule file_length --only-rule type_body_length \
    --only-rule function_body_length App/CreatedVaultReviewValues.swift Tests/ImportDecisionsHeadless.swift
