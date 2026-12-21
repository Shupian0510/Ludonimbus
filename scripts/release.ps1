# The two steps of a release that are done by hand (docs/release-process.md).
#
#   ./scripts/release.ps1        on release/X.Y or hotfix/X.Y.Z: checks
#                                everything, then opens the pull request
#                                into main ("Release X.Y.Z"). Merge a
#                                release branch with "Create a merge
#                                commit", a hotfix with "Squash and merge".
#                                On dev it opens dev -> main, as releases
#                                went before release branches.
#   ./scripts/release.ps1 -Tag   on main, after that pull request is
#                                merged: tags main and pushes the tag.
#                                GitHub Actions
#                                (.github/workflows/release.yml) builds,
#                                signs and publishes.
param([switch]$Tag, [switch]$SkipTests)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $branch = (git rev-parse --abbrev-ref HEAD).Trim()
    if ($Tag -and $branch -ne "main") { throw "Run this on main (currently on '$branch')" }
    if (-not $Tag -and $branch -notmatch '^(release/\d+\.\d+|hotfix/.+|dev)$') {
        throw "Run this on the release/X.Y or hotfix/X.Y.Z branch to release (currently on '$branch')"
    }
    if (git status --porcelain) { throw "Commit or stash your changes first (working tree is not clean)" }
    git fetch origin --tags --quiet
    if ((git rev-parse HEAD).Trim() -ne (git rev-parse "origin/$branch").Trim()) {
        throw "$branch is not the same as origin/$branch; pull (or push through a pull request) first"
    }

    $version = & (Join-Path $PSScriptRoot "check-versions.ps1")
    # The branch names what it ships: release/1.2 ships 1.2.0, hotfix/1.2.1 ships 1.2.1.
    if ($branch -match '^release/(\d+\.\d+)$' -and $version -ne "$($Matches[1]).0") {
        throw "$branch carries version $version; a release branch ships $($Matches[1]).0"
    }
    if ($branch -match '^hotfix/(\d+\.\d+\.\d+)$' -and $version -ne $Matches[1]) {
        throw "$branch carries version $version; set $($Matches[1]) first (scripts/bump-version.ps1)"
    }
    $tagName = "v$version"
    if (git tag -l $tagName) { throw "Tag $tagName already exists; set the next version first (scripts/bump-version.ps1)" }
    $notes = (& (Join-Path $PSScriptRoot "changelog-section.ps1") -Version $version) -join "`n"

    if ($Tag) {
        git tag -a $tagName -m "Ludonimbus $version"
        git push origin $tagName
        Write-Host "Pushed $tagName. Follow the build at https://github.com/Shupian0510/Ludonimbus/actions/workflows/release.yml"
        Write-Host "Afterwards: merge main back into dev, and into a release branch under test (docs/release-process.md)."
        return
    }

    if (-not $SkipTests) {
        cargo test --workspace --exclude ludonimbus-app
        if ($LASTEXITCODE -ne 0) { throw "Rust tests failed" }
        npm --prefix app run build
        if ($LASTEXITCODE -ne 0) { throw "Frontend build failed" }
    }

    $body = Join-Path ([IO.Path]::GetTempPath()) "ludonimbus-release-$version.md"
    [IO.File]::WriteAllText($body, $notes, [Text.UTF8Encoding]::new($false))
    gh pr create --base main --head $branch --title "Release $version" --body-file $body
    if ($LASTEXITCODE -ne 0) { throw "gh pr create failed" }
    $merge = if ($branch -like "hotfix/*") { "Squash and merge" } else { "Create a merge commit" }
    Write-Host "Once the checks pass and the release is approved, merge it with '$merge', then on main: ./scripts/release.ps1 -Tag"
} finally {
    Pop-Location
}
