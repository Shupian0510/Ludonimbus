<!-- 默认向 dev 提交，main 的例外及纯规则范围见 CONTRIBUTING.md 和 docs/release-process.md。 / Target dev by default. See the contribution and release guides for main exceptions. -->

## 改动与基线 / Change and base

<!-- 功能、原行为、预期、反例和依赖。 / Capability, old and expected behavior, regression case and dependencies. -->

## 影响与验证 / Impact and checks

<!-- 只列相关项。共用实现不代表真机已测。 / Include relevant surfaces only. Shared code does not establish hardware coverage. -->

| 入口或环境 / Surface | 已验证、共用、不适用、待验证 / Tested, shared, N/A, pending | 命令、结果或理由 / Evidence |
|---|---|---|
| | | |

## 兼容与交接 / Compatibility and handoff

<!-- 旧客户端或数据影响、未完成项、复现命令、下一步和回滚。 / Older clients and data, open work, reproduction, next step and rollback. -->

## 检查 / Checklist

- [ ] 单一改动，核心测试只用临时数据 / One change, isolated tests for core logic
- [ ] 按需更新规范、影响表和生成类型 / Updated relevant contracts, matrix and generated types
- [ ] 用户可见改动已核对中英文界面、CHANGELOG.md 和网站 / Bilingual UI, changelog and site for visible changes
- [ ] 没有擅改版本号或提交密钥 / No unrequested version changes or secrets
