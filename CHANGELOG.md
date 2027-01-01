<!-- markdownlint-configure-file {"MD024": {"siblings_only": true}} -->

# Changelog

## [v5.1.0](https://github.com/tars-cloud/actions/compare/v5.0.0...17095d00036b02aebade946930f27c970b42bdc2) (2027-01-01)

### Features

- **cache:** make self-hosted S3 caching optional (#347)
  ([17095d0](https://github.com/tars-cloud/actions/commit/17095d00036b02aebade946930f27c970b42bdc2)),
  closes [#347](https://github.com/tars-cloud/actions/issues/347)

### Dependencies

- **deps:** bump actions/create-github-app-token (#344)
  ([225ad25](https://github.com/tars-cloud/actions/commit/225ad25bd7b8082bc90564562c766ba3f998b962)),
  closes [#344](https://github.com/tars-cloud/actions/issues/344)
- **deps:** bump toml_edit (#343)
  ([4a5ee57](https://github.com/tars-cloud/actions/commit/4a5ee572cb587fae1a08d996140a959f0169582d)),
  closes [#343](https://github.com/tars-cloud/actions/issues/343)
- **deps:** bump jsonschema from 0.66.1 to 0.67.0 (#342)
  ([ace5ba5](https://github.com/tars-cloud/actions/commit/ace5ba52bfb73e3e6727d491e85372e74489ddce)),
  closes [#342](https://github.com/tars-cloud/actions/issues/342)
- **deps:** bump cargo-crap from 0.11.0 to 0.13.0 (#341)
  ([b49c3d0](https://github.com/tars-cloud/actions/commit/b49c3d00da42ca17401c7236b40e6dfab30e1e86)),
  closes [#341](https://github.com/tars-cloud/actions/issues/341)

## [v5.0.0](https://github.com/tars-cloud/actions/compare/v4.2.0...v5.0.0) (2026-12-22)

### Features

- optimize v5 workflows with change detection and Cargo CRAP reuse (#325)
  ([64e3c79](https://github.com/tars-cloud/actions/commit/64e3c79e6c2b911499821d2094656fb7fdb98088)),
  closes [#325](https://github.com/tars-cloud/actions/issues/325)

### Fixes

- **ci:** harden update lifecycle retries, probe waits, and cleanup (#335)
  ([4208219](https://github.com/tars-cloud/actions/commit/420821954f840a247469ae8740cfd73cf529ed9e)),
  closes [#335](https://github.com/tars-cloud/actions/issues/335)

### Dependencies

- **deps:** bump the github-actions-deps group across 2 directories with 6
  updates (#329)
  ([fb9130f](https://github.com/tars-cloud/actions/commit/fb9130f18ccf8afb1f4bafac57fe7fae27683baa)),
  closes [#329](https://github.com/tars-cloud/actions/issues/329)
- **deps:** bump jsonschema from 0.65.0 to 0.66.1 (#328)
  ([60b8ae2](https://github.com/tars-cloud/actions/commit/60b8ae25c8c82b8ec386ae004d795be32f0f3898)),
  closes [#328](https://github.com/tars-cloud/actions/issues/328)
- **deps:** bump the github-actions-deps group across 1 directory with 4
  updates (#324)
  ([8691329](https://github.com/tars-cloud/actions/commit/8691329a2aa5949ca8bbace7751e65db0320516c)),
  closes [#324](https://github.com/tars-cloud/actions/issues/324)
- **deps:** bump serde from 1.0.229 to 1.0.230 (#323)
  ([1c2d9c6](https://github.com/tars-cloud/actions/commit/1c2d9c68693f078a465b7ae7838aa8055f73048f)),
  closes [#323](https://github.com/tars-cloud/actions/issues/323)
- **deps:** bump jsonschema from 0.64.1 to 0.65.0 (#322)
  ([8d7548a](https://github.com/tars-cloud/actions/commit/8d7548ac3b40b111045cb565842bee227b945699)),
  closes [#322](https://github.com/tars-cloud/actions/issues/322)

## [v4.2.0](https://github.com/tars-cloud/actions/compare/v4.1.0...v4.2.0) (2026-12-08)

### Features

- support SHA-256 Git repositories (#320)
  ([6c16bd9](https://github.com/tars-cloud/actions/commit/6c16bd930a413662d8971fb64764040bce2c7267)),
  closes [#320](https://github.com/tars-cloud/actions/issues/320)

## [v4.1.0](https://github.com/tars-cloud/actions/compare/v4.0.0...v4.1.0) (2026-12-07)

### Features

- **cargo-crap:** allow cargo-crap 0.6.0+ and update Rust dependencies (#307)
  ([b65917c](https://github.com/tars-cloud/actions/commit/b65917c44492ed72a8d55f03cb177a557abe3f04)),
  closes [#307](https://github.com/tars-cloud/actions/issues/307)

### Fixes

- **trivy:** pass --skip-version-check on Trivy scans (#315)
  ([4e818c5](https://github.com/tars-cloud/actions/commit/4e818c5e16f42697d54627359327dcaa530f92b7)),
  closes [#315](https://github.com/tars-cloud/actions/issues/315)
- **tact:** raise mirror timeout and handle Trivy UTC rollover (#314)
  ([4469d11](https://github.com/tars-cloud/actions/commit/4469d1152970ca9fc9d8aac86f85dc72db299d6c)),
  closes [#314](https://github.com/tars-cloud/actions/issues/314)
- **tact:** allow pinned updates for release publication app token (#311)
  ([914d312](https://github.com/tars-cloud/actions/commit/914d3128a3fce82a0d6989644fdd12857b1fb112)),
  closes [#311](https://github.com/tars-cloud/actions/issues/311)
- **setup-cache:** use github backend for untrusted self-hosted runs (#309)
  ([75f3788](https://github.com/tars-cloud/actions/commit/75f3788220f98050ee9dbef6df32246b811cfa8d)),
  closes [#309](https://github.com/tars-cloud/actions/issues/309)

### Dependencies

- **deps:** update devenv inputs and Rust dependencies (#318)
  ([f9245de](https://github.com/tars-cloud/actions/commit/f9245de9761b3b0d6a6a56c895030eefe94841be)),
  closes [#318](https://github.com/tars-cloud/actions/issues/318)
- **deps:** bump jsonschema from 0.63.2 to 0.64.1 (#317)
  ([238fbf6](https://github.com/tars-cloud/actions/commit/238fbf6263ff5f760077c450e685963a5cf24a3e)),
  closes [#317](https://github.com/tars-cloud/actions/issues/317)
- **deps:** bump the github-actions-deps group across 2 directories with 6
  updates (#305)
  ([7020171](https://github.com/tars-cloud/actions/commit/7020171b101aa0ae073295d684841b3cf83be71a)),
  closes [#305](https://github.com/tars-cloud/actions/issues/305)

## [v4.0.0](https://github.com/tars-cloud/actions/compare/v3.15.0...v4.0.0) (2026-11-25)

### Features

- streamline v4 workflows, orphan crap branch and TARS_CLOUD_S3_* config
  (#298)
  ([289704a](https://github.com/tars-cloud/actions/commit/289704a91b995284e16a2416233dc64ae6c563d4)),
  closes [#298](https://github.com/tars-cloud/actions/issues/298)
- **releases:** make repository and consumer releases self-healing (#291)
  ([90e0c14](https://github.com/tars-cloud/actions/commit/90e0c1474f434bf08b5e2d499262f7d86ca2788a)),
  closes [#291](https://github.com/tars-cloud/actions/issues/291)
- **consumer-ci:** expose GITHUB_TOKEN to run_lint (#273)
  ([5d7bde4](https://github.com/tars-cloud/actions/commit/5d7bde4b39b307e32cfda2e1cf664bab90876ec8)),
  closes [#273](https://github.com/tars-cloud/actions/issues/273)

### Fixes

- **convco:** standardize repository Convco config on .versionrc (#294)
  ([f90c6a3](https://github.com/tars-cloud/actions/commit/f90c6a33b1a4867497206ae4fe271ba181265fd4)),
  closes [#294](https://github.com/tars-cloud/actions/issues/294)
- use devenv main until rolling is updated (#289)
  ([de2f95a](https://github.com/tars-cloud/actions/commit/de2f95a4c80162e530dc30a206a5b4075cf9131a)),
  closes [#289](https://github.com/tars-cloud/actions/issues/289)
- convco and foreign-system probe error reporting (#275)
  ([f98acaf](https://github.com/tars-cloud/actions/commit/f98acafa51ac9cdb1604115f230863cbee4d0ce9)),
  closes [#275](https://github.com/tars-cloud/actions/issues/275)

### Dependencies

- **deps:** bump cachix/install-nix-action (#280)
  ([80ecf08](https://github.com/tars-cloud/actions/commit/80ecf0808c9d038914b0e4a5413213532e2cd37d)),
  closes [#280](https://github.com/tars-cloud/actions/issues/280)
- **deps:** bump nix from 0.31.3 to 0.32.0 (#279)
  ([da84cb3](https://github.com/tars-cloud/actions/commit/da84cb3b9e3768362ba3c77456d2bc15eca0a0a5)),
  closes [#279](https://github.com/tars-cloud/actions/issues/279)
- **deps:** bump clap from 4.6.7 to 4.6.8 (#278)
  ([e54ebbf](https://github.com/tars-cloud/actions/commit/e54ebbfb85e1786bb90fec641f1fc79feaff5a82)),
  closes [#278](https://github.com/tars-cloud/actions/issues/278)
- **deps:** bump jsonschema from 0.60.2 to 0.61.1 (#265)
  ([0ac5126](https://github.com/tars-cloud/actions/commit/0ac512628f0fdaee3f908ac10ea76ddf30e123c0)),
  closes [#265](https://github.com/tars-cloud/actions/issues/265)
- **deps:** bump the github-actions-deps group across 2 directories with 2
  updates (#266)
  ([4cd36cc](https://github.com/tars-cloud/actions/commit/4cd36ccfec0ecfc4b0dd760cbec3cb0a4ded099a)),
  closes [#266](https://github.com/tars-cloud/actions/issues/266)

## [v3.15.0](https://github.com/tars-cloud/actions/compare/v3.14.0...v3.15.0) (2026-11-14)

### Features

- **trivy:** add 30m scan-timeout input and align workflow timeouts (#258)
  ([ef79e92](https://github.com/tars-cloud/actions/commit/ef79e92174e13508e5565c5d8ac84a59cfa2db93)),
  closes [#258](https://github.com/tars-cloud/actions/issues/258)

### Fixes

- **codeql:** expose fallback which shim for Python extraction (#253)
  ([dcc1dcf](https://github.com/tars-cloud/actions/commit/dcc1dcfd00534b8195cd60e7fb7f4c729c968a8c)),
  closes [#253](https://github.com/tars-cloud/actions/issues/253)
  [#252](https://github.com/tars-cloud/actions/issues/252)

## [v3.14.0](https://github.com/tars-cloud/actions/compare/v3.13.3...v3.14.0) (2026-11-11)

### Features

- **trivy:** use published database mirror packages (#246)
  ([9fbc421](https://github.com/tars-cloud/actions/commit/9fbc42104e7fbb5fe26250370df79d20c35a6dfb)),
  closes [#246](https://github.com/tars-cloud/actions/issues/246)

### Dependencies

- **deps:** bump the github-actions-deps group across 1 directory with 4
  updates (#244)
  ([0302d13](https://github.com/tars-cloud/actions/commit/0302d137ca08a5c037ec082ce324c3dad622c8cb)),
  closes [#244](https://github.com/tars-cloud/actions/issues/244)
- **deps:** bump toml_edit (#243)
  ([24b128d](https://github.com/tars-cloud/actions/commit/24b128d74a0a5efb3d1da375775dc82a461066e8)),
  closes [#243](https://github.com/tars-cloud/actions/issues/243)

### [v3.13.3](https://github.com/tars-cloud/actions/compare/v3.13.2...v3.13.3) (2026-11-06)

#### Fixes

- **releases:** refresh unpublished consumer releases (#235)
  ([7b9c28b](https://github.com/tars-cloud/actions/commit/7b9c28b61f7b6b081d4a729f5b4bad82a978aca1)),
  closes [#235](https://github.com/tars-cloud/actions/issues/235)

### [v3.13.2](https://github.com/tars-cloud/actions/compare/v3.13.1...v3.13.2) (2026-11-04)

#### Fixes

- Grant Workflows Write to Release Publication App Token (#227)
  ([37b387f](https://github.com/tars-cloud/actions/commit/37b387f6ea7fc880a93df3e9a5d523a683eee189)),
  closes [#227](https://github.com/tars-cloud/actions/issues/227)

### [v3.13.1](https://github.com/tars-cloud/actions/compare/v3.13.0...v3.13.1) (2026-11-02)

#### Fixes

- Keep Cancelled Security Runs Neutral and Avoid Duplicate PR Checks (#219)
  ([af12f31](https://github.com/tars-cloud/actions/commit/af12f317bafa65db222333657738704a406c032e)),
  closes [#219](https://github.com/tars-cloud/actions/issues/219)
- Prevent Self-Triggering Cargo CRAP and Release Loops (#209)
  ([3c0ee77](https://github.com/tars-cloud/actions/commit/3c0ee77c1d9f66e52a49b0b3f5dc28a623315e27)),
  closes [#209](https://github.com/tars-cloud/actions/issues/209)

#### Dependencies

- **deps:** bump jsonschema from 0.59.0 to 0.60.2 (#216)
  ([c4d5490](https://github.com/tars-cloud/actions/commit/c4d5490a20acb086c03b240b921ba3b7c9353ed9)),
  closes [#216](https://github.com/tars-cloud/actions/issues/216)
- **deps:** bump pulldown-cmark from 0.13.4 to 0.13.5 (#217)
  ([a347c9d](https://github.com/tars-cloud/actions/commit/a347c9d65a95d4f804556d52ad193ff72e4629d5)),
  closes [#217](https://github.com/tars-cloud/actions/issues/217)
- **deps:** bump cachix/install-nix-action (#218)
  ([a7b93d9](https://github.com/tars-cloud/actions/commit/a7b93d9601fe60dcea3925ba7067faeb10d89180)),
  closes [#218](https://github.com/tars-cloud/actions/issues/218)

## [v3.13.0](https://github.com/tars-cloud/actions/compare/v3.12.0...v3.13.0) (2026-10-30)

### Features

- Add Declarative Database Mirrors and Repository SecOps (#202)
  ([6ebea5c](https://github.com/tars-cloud/actions/commit/6ebea5c6c3728c39ae8b40a6862f1a139395fe67)),
  closes [#202](https://github.com/tars-cloud/actions/issues/202)
- **release:** support App tokens for Rust publication (#197)
  ([23e1efa](https://github.com/tars-cloud/actions/commit/23e1efa9ce6a784b8ec545dacef92cc45b44c894)),
  closes [#197](https://github.com/tars-cloud/actions/issues/197)

### Fixes

- Correct Database Mirror Package Version Pagination (#205)
  ([560d4cd](https://github.com/tars-cloud/actions/commit/560d4cde342ce5b276f1178b651e1f04c06634fc)),
  closes [#205](https://github.com/tars-cloud/actions/issues/205)

## [v3.12.0](https://github.com/tars-cloud/actions/compare/v3.11.1...v3.12.0) (2026-10-25)

### Features

- support client-id and dependency-client-id across actions and workflows
  (#187)
  ([201a44d](https://github.com/tars-cloud/actions/commit/201a44d69df971a338c932e908deccd19bb8441d)),
  closes [#187](https://github.com/tars-cloud/actions/issues/187)

### Dependencies

- **deps:** bump jsonschema from 0.58.6 to 0.59.0 (#185)
  ([ab381ce](https://github.com/tars-cloud/actions/commit/ab381ce1899343a31591c9455da91c493e11d61a)),
  closes [#185](https://github.com/tars-cloud/actions/issues/185)
- **deps:** bump the github-actions-deps group across 1 directory with 4
  updates (#186)
  ([afc85d2](https://github.com/tars-cloud/actions/commit/afc85d252175c25be39aba9c107abe63e4319a0b)),
  closes [#186](https://github.com/tars-cloud/actions/issues/186)

### [v3.11.1](https://github.com/tars-cloud/actions/compare/v3.11.0...v3.11.1) (2026-10-23)

#### Fixes

- use captured merge parent for CRAP baseline (#180)
  ([1029c87](https://github.com/tars-cloud/actions/commit/1029c873e72327cac2babe945966a44d0ceace71)),
  closes [#180](https://github.com/tars-cloud/actions/issues/180)

## [v3.11.0](https://github.com/tars-cloud/actions/compare/v3.10.0...v3.11.0) (2026-10-23)

### Features

- add consistent pipeline debug logging (#173)
  ([74f7e6b](https://github.com/tars-cloud/actions/commit/74f7e6bfe04bd5b998e7e34a665e674d6e26f0db)),
  closes [#173](https://github.com/tars-cloud/actions/issues/173)

## [v3.10.0](https://github.com/tars-cloud/actions/compare/v3.9.0...v3.10.0) (2026-10-20)

### Features

- replace unpublished Rust candidates through fresh approval (#167)
  ([47f5d77](https://github.com/tars-cloud/actions/commit/47f5d771bdcc47fae01d9fcc451c44d94c915ce0)),
  closes [#167](https://github.com/tars-cloud/actions/issues/167)

## [v3.9.0](https://github.com/tars-cloud/actions/compare/v3.8.1...v3.9.0) (2026-10-20)

### Features

- recover approved Rust releases with newer workflows (#161)
  ([56ecbdd](https://github.com/tars-cloud/actions/commit/56ecbdd6596a3828f9e671a04bc5ab94785b20e3)),
  closes [#161](https://github.com/tars-cloud/actions/issues/161)

### [v3.8.1](https://github.com/tars-cloud/actions/compare/v3.8.0...v3.8.1) (2026-10-19)

#### Fixes

- **devenv:** expose hosted SDK cleanup in CI and updater (#153)
  ([d4376e9](https://github.com/tars-cloud/actions/commit/d4376e9934ad3250bcf87c91fb7cd4d1c85f5015)),
  closes [#153](https://github.com/tars-cloud/actions/issues/153)

## [v3.8.0](https://github.com/tars-cloud/actions/compare/v3.7.0...v3.8.0) (2026-10-19)

### Features

- **trivy:** add opt-in hosted SDK cleanup (#147)
  ([4f324ff](https://github.com/tars-cloud/actions/commit/4f324ff511cc8cbd209550dddcd8b81648da94ce)),
  closes [#147](https://github.com/tars-cloud/actions/issues/147)

## [v3.7.0](https://github.com/tars-cloud/actions/compare/v3.6.1...v3.7.0) (2026-10-19)

### Features

- more CRAP (#139)
  ([e82271b](https://github.com/tars-cloud/actions/commit/e82271b5ffda60a46ec7cb1f5f60fec9e77e2986)),
  closes [#139](https://github.com/tars-cloud/actions/issues/139)

### Dependencies

- **deps:** bump the github-actions-deps group across 1 directory with 4
  updates (#142)
  ([13358a7](https://github.com/tars-cloud/actions/commit/13358a7689dbec76f5d7e4cbd4261422ca95712e)),
  closes [#142](https://github.com/tars-cloud/actions/issues/142)

### [v3.6.1](https://github.com/tars-cloud/actions/compare/v3.6.0...v3.6.1) (2026-10-19)

#### Dependencies

- **deps:** bump toml_edit (#129)
  ([8cbeea3](https://github.com/tars-cloud/actions/commit/8cbeea3954968187ee9a16dbb6e0bb266a6a6f16)),
  closes [#129](https://github.com/tars-cloud/actions/issues/129)
- **deps:** bump the github-actions-deps group across 2 directories with 6
  updates (#130)
  ([d3996e5](https://github.com/tars-cloud/actions/commit/d3996e5c86878aaeee76dce0e396b6f1faac4dcd)),
  closes [#130](https://github.com/tars-cloud/actions/issues/130)
- **deps:** bump serde_json from 1.0.151 to 1.0.154 (#128)
  ([ee9cd35](https://github.com/tars-cloud/actions/commit/ee9cd3582cf170ad5f1b0c34f398adaab9532bb1)),
  closes [#128](https://github.com/tars-cloud/actions/issues/128)

## [v3.6.0](https://github.com/tars-cloud/actions/compare/v3.5.0...v3.6.0) (2026-10-17)

### Features

- add LLVM merge policy and opt-in hosted cleanup (#122)
  ([7687ad9](https://github.com/tars-cloud/actions/commit/7687ad994534776e779259ff8c1b188a1a52a1f7)),
  closes [#122](https://github.com/tars-cloud/actions/issues/122)

## [v3.5.0](https://github.com/tars-cloud/actions/compare/v3.4.0...v3.5.0) (2026-10-17)

### Features

- **crap:** support merge queues and strict bootstrap (#116)
  ([a9f4681](https://github.com/tars-cloud/actions/commit/a9f4681eff594631128f339bbb5e978e88aa7efa)),
  closes [#116](https://github.com/tars-cloud/actions/issues/116)

## [v3.4.0](https://github.com/tars-cloud/actions/compare/v3.3.0...v3.4.0) (2026-10-16)

### Features

- **crap:** warn and pass on unbootstrapped initial runs (#105)
  ([1aea74f](https://github.com/tars-cloud/actions/commit/1aea74ff5b8b5e63f7c62b8695e07ac86435623f)),
  closes [#105](https://github.com/tars-cloud/actions/issues/105)

### Dependencies

- **deps:** bump the github-actions-deps group across 1 directory with 2
  updates (#104)
  ([112c5b8](https://github.com/tars-cloud/actions/commit/112c5b831c6c116cf9b2a037df0e8f4cd5001c9b)),
  closes [#104](https://github.com/tars-cloud/actions/issues/104)
- **deps:** bump jsonschema from 0.58.5 to 0.58.6 (#103)
  ([6050c3a](https://github.com/tars-cloud/actions/commit/6050c3a03a600bb4fffe01302a9d522d16499a9c)),
  closes [#103](https://github.com/tars-cloud/actions/issues/103)

## [v3.3.0](https://github.com/tars-cloud/actions/compare/v3.2.0...v3.3.0) (2026-10-08)

### Features

- **ci:** add deterministic TARS Cloud runner selection (#90)
  ([2762a73](https://github.com/tars-cloud/actions/commit/2762a73affc51ae63fc5ac5d9d0a4304488b7be0)),
  closes [#90](https://github.com/tars-cloud/actions/issues/90)

### Fixes

- **tact:** kill timed-out children before reaping (#97)
  ([291024c](https://github.com/tars-cloud/actions/commit/291024ce5dd84c7d52fe00f777241a0870632242)),
  closes [#97](https://github.com/tars-cloud/actions/issues/97)
- **ci:** restrict Devenv PR probe to numeric fixture branches (#95)
  ([a172761](https://github.com/tars-cloud/actions/commit/a172761ded1f9e18b60c1c2783e278521a251f5a)),
  closes [#95](https://github.com/tars-cloud/actions/issues/95)

## [v3.2.0](https://github.com/tars-cloud/actions/compare/v3.1.0...v3.2.0) (2026-10-05)

### Features

- **ci:** add shared consumer setup and runner controls (#82)
  ([fda9bd4](https://github.com/tars-cloud/actions/commit/fda9bd4ce72b81d9bfb90d9597bb647b90a49f64)),
  closes [#82](https://github.com/tars-cloud/actions/issues/82)

## [v3.1.0](https://github.com/tars-cloud/actions/compare/v3.0.1...v3.1.0) (2026-10-04)

### Features

- **cargo-crap:** gate thresholds and warn on regressions (#56)
  ([3f76e31](https://github.com/tars-cloud/actions/commit/3f76e3114a59814dccd750f6687e35c95c331f8c)),
  closes [#56](https://github.com/tars-cloud/actions/issues/56)
- **cargo-crap:** add reusable coverage and regression CI (#53)
  ([fab732b](https://github.com/tars-cloud/actions/commit/fab732beb6d890f4e0314058bc21c0ff54485344)),
  closes [#53](https://github.com/tars-cloud/actions/issues/53)

### Fixes

- **ci:** repair release lockfiles and clean CRAP commit messages (#77)
  ([ef30332](https://github.com/tars-cloud/actions/commit/ef30332f72871a4be25882af6e56f5d8ea93cdea)),
  closes [#77](https://github.com/tars-cloud/actions/issues/77)
- **cargo-crap:** queue publishers and distinguish fixture PRs (#73)
  ([f0c7093](https://github.com/tars-cloud/actions/commit/f0c709361d0f0bd4ed8747eecff60924efb942c4)),
  closes [#73](https://github.com/tars-cloud/actions/issues/73)
- **ci:** respect repository merge methods in CRAP lifecycle (#70)
  ([fec6c65](https://github.com/tars-cloud/actions/commit/fec6c65b657f1a53f55c8922c40328c5918a47d6)),
  closes [#70](https://github.com/tars-cloud/actions/issues/70)
- **cargo-crap:** recognise GitHub-signed App commits (#66)
  ([3091207](https://github.com/tars-cloud/actions/commit/3091207673b9eb51d2723dfc70a61dfb69662107)),
  closes [#66](https://github.com/tars-cloud/actions/issues/66)
- **ci:** authenticate CRAP lifecycle with the CI App (#62)
  ([3cca810](https://github.com/tars-cloud/actions/commit/3cca8108326825adfae8ac06f3a1c7e692e6cc68)),
  closes [#62](https://github.com/tars-cloud/actions/issues/62)
- **ci:** make the CodeQL workflow timeout configurable (#51)
  ([4359380](https://github.com/tars-cloud/actions/commit/43593806caaf40b5d2f86a52c6f2fb26bcc37d2d)),
  closes [#51](https://github.com/tars-cloud/actions/issues/51)
- **ci:** make the Trivy workflow timeout configurable (#50)
  ([f6a6010](https://github.com/tars-cloud/actions/commit/f6a6010b4d78b9a7517f82624ff954b085470c69)),
  closes [#50](https://github.com/tars-cloud/actions/issues/50)

### Dependencies

- **deps:** bump jsonschema from 0.58.2 to 0.58.3 (#54)
  ([e8aafef](https://github.com/tars-cloud/actions/commit/e8aafeff8f8e6209309e01313d64a036df5cda61)),
  closes [#54](https://github.com/tars-cloud/actions/issues/54)

### [v3.0.1](https://github.com/tars-cloud/actions/compare/v3.0.0...v3.0.1) (2026-09-30)

#### Fixes

- **ci:** distinguish matrix variant job names (#46)
  ([5bd72ab](https://github.com/tars-cloud/actions/commit/5bd72ab1fe270ea7c27272baf958f28b0f14adef)),
  closes [#46](https://github.com/tars-cloud/actions/issues/46)

## [v3.0.0](https://github.com/tars-cloud/actions/compare/v2.3.0...v3.0.0) (2026-09-30)

### ⚠ BREAKING CHANGE

- Reusable workflow paths use purpose-prefixed .yaml names.
  Composite metadata files now use action.yaml. Update consumer calls for v3.

### Features

- standardize workflow naming and YAML style (#32)
  ([98e54e6](https://github.com/tars-cloud/actions/commit/98e54e66c696f94c929ee1bc14154ac4d26edf55)),
  closes [#32](https://github.com/tars-cloud/actions/issues/32)
- add reusable devenv dependency update workflow (#28)
  ([e7addd7](https://github.com/tars-cloud/actions/commit/e7addd7f0d08737471f8627199daf6cbdb3be639)),
  closes [#28](https://github.com/tars-cloud/actions/issues/28)

### Fixes

- **ci:** match update probe by workflow path (#39)
  ([a71b4f4](https://github.com/tars-cloud/actions/commit/a71b4f48d5375b4968ed484efefc544daf0c2f29)),
  closes [#39](https://github.com/tars-cloud/actions/issues/39)
- **devenv:** support clean consumers and nixpkgs Convco (#27)
  ([889dfeb](https://github.com/tars-cloud/actions/commit/889dfeb06283fa5142ef72437136e6ac8f3291d0)),
  closes [#27](https://github.com/tars-cloud/actions/issues/27)

### Dependencies

- **deps:** bump peter-evans/create-pull-request (#36)
  ([61249df](https://github.com/tars-cloud/actions/commit/61249dfde45990c19612851b1dc99be8c32fc26c)),
  closes [#36](https://github.com/tars-cloud/actions/issues/36)
- **deps:** bump jsonschema from 0.57.0 to 0.58.0 (#34)
  ([5c38dcb](https://github.com/tars-cloud/actions/commit/5c38dcbe4b98c0f5d7d2521af2674cf2949f5960)),
  closes [#34](https://github.com/tars-cloud/actions/issues/34)

## [v2.3.0](https://github.com/tars-cloud/actions/compare/v2.2.0...v2.3.0) (2026-09-28)

### Features

- **release-rust:** add reusable Cargo release lifecycle (#24)
  ([7bd083a](https://github.com/tars-cloud/actions/commit/7bd083a781a71264d2997df06a533d4bb4e722a4)),
  closes [#24](https://github.com/tars-cloud/actions/issues/24)

### Fixes

- **release-rust:** correct repository metadata API endpoint (#25)
  ([ce792e6](https://github.com/tars-cloud/actions/commit/ce792e6556fc1921833f225aee35e1c2e4f833e3)),
  closes [#25](https://github.com/tars-cloud/actions/issues/25)

## [v2.2.0](https://github.com/tars-cloud/actions/compare/v2.1.0...v2.2.0) (2026-09-27)

### Features

- **devenv:** support CodeQL toolchains and efficient emulation (#22)
  ([42454d8](https://github.com/tars-cloud/actions/commit/42454d873937196488a9304b043ca76152d0ab68)),
  closes [#22](https://github.com/tars-cloud/actions/issues/22)

## [v2.1.0](https://github.com/tars-cloud/actions/compare/v2.0.0...v2.1.0) (2026-09-27)

### Features

- **release:** automate preparation of a single release PR (#19)
  ([8e83e1b](https://github.com/tars-cloud/actions/commit/8e83e1bb3af94deebfe43779750ecaeee604ce61)),
  closes [#19](https://github.com/tars-cloud/actions/issues/19)

### Fixes

- **ci:** give workflow jobs distinct readable names (#21)
  ([bff0c0f](https://github.com/tars-cloud/actions/commit/bff0c0fe1f698815a09e914c66318813d4701636)),
  closes [#21](https://github.com/tars-cloud/actions/issues/21)

## [v2.0.0](https://github.com/tars-cloud/actions/compare/v1.1.0...v2.0.0) (2026-09-27)

### ⚠ BREAKING CHANGE

- configure Cachix in the consumer devenv environment; the Nix cache composite action and its inputs are removed.

- feat(security): add reusable Trivy and CodeQL workflows

- fix(tact): include workflow examples in the Nix source

### Features

- **security:** add shared scans and remove composite Cachix (#15)
  ([8916e7c](https://github.com/tars-cloud/actions/commit/8916e7c5c876db9b5722b5dd807fea40a5f5267e)),
  closes [#15](https://github.com/tars-cloud/actions/issues/15)

### Fixes

- **ci:** allow Dependabot pin updates and absent results (#17)
  ([9e12677](https://github.com/tars-cloud/actions/commit/9e126777266b75d894b6d74ff97c2456e70f7745)),
  closes [#17](https://github.com/tars-cloud/actions/issues/17)

### Dependencies

- **deps:** bump the github-actions-deps group across 1 directory with 4
  updates (#16)
  ([1dd8190](https://github.com/tars-cloud/actions/commit/1dd81904176dc1249f97f18656d949d789994d7f)),
  closes [#16](https://github.com/tars-cloud/actions/issues/16)

## [v1.1.0](https://github.com/tars-cloud/actions/compare/v1.0.0...v1.1.0) (2026-09-25)

### Features

- **run-devenv:** expose optional structured JSON results (#13)
  ([c83869e](https://github.com/tars-cloud/actions/commit/c83869ed634aa33050cc74e3499f6185301d69bf)),
  closes [#13](https://github.com/tars-cloud/actions/issues/13)

## [v1.0.0](https://github.com/tars-cloud/actions/compare/v0.1.0...v1.0.0) (2026-09-25)

### ⚠ BREAKING CHANGE

- move cachix-name and cachix-token inputs, and references to cachix-mode, from setup-cache to setup-nix-cache.

- fix(ci): capture expected failures without error annotations

Label reporting smoke-test summaries as intentional fixture data and assert exit 7 inside a successful step. Run missing-Trivy checks through Tact so expected diagnostics are captured instead of annotating successful jobs.

- fix(tact): retain tool PATH in isolated reporting test

The reporting regression test cleared PATH before launching Bash, so the Nix package build could not find the executable. Preserve the declared build-tool PATH while clearing the remaining environment. Verified by reproducing the failure and rebuilding nix/packages/tact.nix successfully.

- feat: support pinned devenv execution and Cachix controls

- feat: add cache diagnostics and validated action examples

### Features

- separate caches and standardize devenv workflows (#9)
  ([7352943](https://github.com/tars-cloud/actions/commit/7352943188db88e2024371da1febcab1336ea995)),
  closes [#9](https://github.com/tars-cloud/actions/issues/9)

### Fixes

- **release:** allow repeated sections across changelog versions (#11)
  ([4919a0e](https://github.com/tars-cloud/actions/commit/4919a0e666a2a907b38ad3405d25e0f07ddc6c99)),
  closes [#11](https://github.com/tars-cloud/actions/issues/11)

### Dependencies

- **deps:** bump jsonschema from 0.56.0 to 0.57.0 (#10)
  ([dd9c881](https://github.com/tars-cloud/actions/commit/dd9c881c6dbb8ae8f68de68ae2ac7a56434195bc)),
  closes [#10](https://github.com/tars-cloud/actions/issues/10)

## v0.1.0 (2026-09-24)

### ⚠ BREAKING CHANGE

- consumers must reference tars-cloud/actions/composite/&lt;action&gt;@&lt;ref&gt;.

- feat(cache): identify consumer caches and verify live S3 lifecycle

- fix(cache): start the consumer cache format at v1

- fix(cache): keep archive paths portable across runners

- fix(cache): isolate Nix compiler changes and validate remote consumers

### Features

- **release:** fix changelog versions and publish after trunk CI (#7)
  ([5536799](https://github.com/tars-cloud/actions/commit/5536799222a347486105b8629d69c38e2bc3cbc3)),
  closes [#7](https://github.com/tars-cloud/actions/issues/7)
- add releases, status reporting and composite action layout (#3)
  ([b5d6cb9](https://github.com/tars-cloud/actions/commit/b5d6cb98dfbd99c71b18f7cefe29b80963cf8c30)),
  closes [#3](https://github.com/tars-cloud/actions/issues/3)

### Fixes

- **release:** escape HTML-like text in generated changelogs (#5)
  ([83c7bcd](https://github.com/tars-cloud/actions/commit/83c7bcdbcaaa5c1cfce85644c25a3dbdfc88606c)),
  closes [#5](https://github.com/tars-cloud/actions/issues/5)
- **release:** prepare versions without cached dependency sources (#4)
  ([c90cbda](https://github.com/tars-cloud/actions/commit/c90cbdadcde66834039906b463ba325e80a00d5b)),
  closes [#4](https://github.com/tars-cloud/actions/issues/4)

### Dependencies

- **deps:** bump nix from 0.30.1 to 0.31.3 (#2)
  ([d593846](https://github.com/tars-cloud/actions/commit/d5938466b5ade53b14db4b736c36b483a5b453c3)),
  closes [#2](https://github.com/tars-cloud/actions/issues/2)
