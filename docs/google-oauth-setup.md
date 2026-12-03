# 创建 Google OAuth 客户端（发布者做一次）

Ludonimbus 用 Google 官方的「桌面应用」登录方式连接 Google Drive。**只有发布者需要做下面这些步骤，而且只做一次**。做完后把 Client ID 内置进发布包，用户只需要点「连接 Google Drive」并登录自己的账号。

开发阶段还没内置时，可以把下面得到的 Client ID / Client secret 填到 Ludonimbus「设置 → 云盘 → Google Drive」里使用。

## 1. 创建项目并启用 API

1. 打开 [Google Cloud Console](https://console.cloud.google.com/)，新建一个项目（例如 `Ludonimbus`）。
2. 进入「API 和服务 → 库」，搜索 **Google Drive API**，点「启用」。
3. 同样启用 **Google Picker API**：「游戏本体」里「从 Google Drive 选…」打开的文件选择器要用它。已有的项目补上这一步就行，不用新的权限范围，用户也不用重新登录。

## 2. 配置 OAuth 同意屏幕

进入「API 和服务 → OAuth 同意屏幕」（新版界面叫「Google Auth Platform」）：

1. 用户类型选 **外部（External）**。
2. 「Branding（品牌）」页填写：
   - App name：`Ludonimbus`
   - User support email、Developer contact information（页面最底部）：你的邮箱
   - App home page：`https://shupian0510.github.io/Ludonimbus/`
   - Application privacy policy link：`https://shupian0510.github.io/Ludonimbus/privacy.html`
   - Authorized domains：`shupian0510.github.io`
   - Logo 先不要上传（上传 Logo 会触发品牌验证）

   主页和隐私政策是文档站（`website/`，由 `.github/workflows/docs.yml` 发布到 GitHub Pages）的首页和 `privacy.html`；隐私政策的正文在 `website/parts/privacy-zh.md` 和 `privacy-en.md`。这两个地址不能改。
3. 「数据访问 / 范围」里添加：
   - `https://www.googleapis.com/auth/drive.file`（非敏感范围：只能访问本应用创建的文件和用户在 Google 的文件选择器里选的文件）
   - `openid`、`.../auth/userinfo.email`（用来显示已登录的账号）
4. **把发布状态改为「正式版（In production）」。**
   停在「测试」状态时，refresh token 7 天就会过期，用户每周都要重新登录。只申请上面这些非敏感范围时，切到正式版不需要提交受限范围的安全评估。

## 3. 创建 OAuth 客户端

1. 「API 和服务 → 凭据 → 创建凭据 → OAuth 客户端 ID」。
2. 应用类型选 **桌面应用（Desktop app）**。
3. 创建后记下 **Client ID** 和 **Client secret**。

桌面应用的 client secret 在 Google 的设计里本来就不是机密（它会随应用分发），但仍建议不要直接写进仓库，而是在构建时通过环境变量注入。

## 4. 把 Client ID 内置进发布包

在仓库根目录建一个 `secrets.local.env`（已被 git 忽略，不会提交）：

```
LUDONIMBUS_GOOGLE_CLIENT_ID=xxxx.apps.googleusercontent.com
LUDONIMBUS_GOOGLE_CLIENT_SECRET=GOCSPX-xxxx
```

然后运行发布脚本，它会读取这两个值并在编译时内置进桌面应用和 Steam 启动包装器：

```powershell
./scripts/build-release.ps1
```

也可以不建文件，直接设置同名环境变量再运行脚本。

在 GitHub Actions 里把它们存成仓库 Secrets（`Settings → Secrets and variables → Actions`），在构建步骤里作为环境变量传入。

## 说明

- 用户的存档会放在**他自己**的 Google Drive「Ludonimbus」文件夹里，网页版 Drive 能直接看到和下载。
- `drive.file` 范围下，不同 Google Cloud 项目之间互相看不到对方创建的文件。所以用户如果在设置里改用自己的 Client ID，就看不到之前用官方版上传的存档（反过来也一样）。
- 从 Drive 选已有文件走的是桌面应用的 [Google Picker 流程](https://developers.google.com/workspace/drive/picker/guides/desktop-mobile-picker)（`oauth::pick_files`）：同一种登录页，参数 `trigger_onepick=true`，结果在回调的 `picked_file_ids` 里。选中的文件授权给整个项目，所以其他设备上的登录（桌面和电视客户端）也读得到。这次登录用 `access_type=online`，不会多出一个 refresh token。用自己 Client ID 的用户要在自己的项目里启用 Picker API。
- 登录凭据（refresh token）保存在 Windows 凭据管理器里，不写入明文配置文件。
- 每台设备各有自己的 refresh token，同一个账号在同一个客户端下最多 100 个，超过时最早的失效。代码里**不要**调用 Google 的 `revoke`：[撤销任何一个令牌](https://developers.google.com/identity/protocols/oauth2/native-app#tokenrevoke)都会让这个账号在整个项目（桌面和电视两个客户端）的所有设备退出登录。
