# 百度网盘

用百度账号登录就能连接（实验性）。百度网盘开放平台只给审核过的应用开放接口，Ludonimbus 和[夸克网盘](./quark.md)一样借助开源工具 [OpenList](https://github.com/OpenListTeam/OpenList) 连接，用的是 OpenList 令牌服务（api.oplist.org）的百度应用，所以不用自己申请应用。

## 连接

1. 打开「设置 → 云盘」，找到「百度网盘（实验性）」，点「下载并连接」。第一次要下载 OpenList 组件（和夸克网盘共用，约 57 MB，来自 OpenList 在 GitHub 的官方发布页，下载后校验 SHA-256）。
2. 弹出「登录百度网盘」窗口：先打开 OpenList 的令牌页，自动跳到百度的登录页。登录百度账号、同意授权。
3. 授权后窗口自动关闭，设置页显示「已连接百度网盘」。

存档放在网盘根目录下的「Ludonimbus」文件夹。

::: info 关于 OpenList 令牌服务
百度的访问令牌每隔一段时间要续期，续期由本机的 OpenList 发给 api.oplist.org 完成（这是 OpenList 项目运营的服务，不是 Ludonimbus 的开发者）。存档只在你的电脑和百度之间传输，不经过这个服务。详见[隐私政策](../privacy.md)。
:::

## 用自己的百度应用（进阶）

在百度网盘开放平台自己创建了应用的话，可以不经过 OpenList：百度网盘那一行的「⋯ → 用自己的百度应用…」，填 AppKey、SecretKey 和应用名称，按提示授权。存档放在 `我的应用数据/<应用名称>` 里。

## 速度

百度网盘对非会员的下载有限速，拉取较大的存档（或[游戏本体备份](../features/game-backup.md)）时要多等一会儿。

## 其他选择

[夸克网盘](./quark.md)扫码登录就能用，[坚果云](./webdav.md#jianguoyun)三步生成应用密码就能用。以后想换云盘，存档可以一键复制过去，见[换云盘与复制存档](./switching.md)。
