<p align="center"><img src="assets/branding/bwliss-icon.svg" width="128" alt=""></p>
<h1 align="center">Bwliss Shell</h1>
<p align="center">The bar, dock, and desktop for Bwliss.</p>

<p align="center">
  <a href="https://github.com/bwliss/bwliss-shell/blob/main/Cargo.toml">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/version-v0.1.0.svg?variant=secondary&size=sm&mode=dark&logo=git">
      <img alt="Version" src="https://shieldcn.dev/badge/version-v0.1.0.svg?variant=secondary&size=sm&mode=light&logo=git">
    </picture>
  </a>
  <a href="https://github.com/bwliss/bwliss-shell/actions/workflows/ci.yml">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/CI-GitHub%20Actions.svg?variant=secondary&size=sm&mode=dark&logo=githubactions">
      <img alt="CI" src="https://shieldcn.dev/badge/CI-GitHub%20Actions.svg?variant=secondary&size=sm&mode=light&logo=githubactions">
    </picture>
  </a>
  <a href="LICENSE">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/license-MPL--2.0.svg?variant=secondary&size=sm&mode=dark&logo=lu:scale">
      <img alt="License" src="https://shieldcn.dev/badge/license-MPL--2.0.svg?variant=secondary&size=sm&mode=light&logo=lu:scale">
    </picture>
  </a>
</p>

Install the desktop from [Bwliss](https://github.com/bwliss/bwliss). On first login, onboarding helps you choose a wallpaper, theme, and fonts.

The shell runs the launcher, notifications, Control Centre, desktop widgets, and lock screen. Use `bwlissctl settings open`, `bwlissctl launcher toggle`, or `bwlissctl screenshot` from a terminal in the session. Preferences live in `${XDG_CONFIG_HOME:-$HOME/.config}/bwliss/preferences.json`.

Build from the umbrella checkout with `make build-shell`. The renderer needs hardware Vulkan and the installed `libglint.so`.

for inquiries, contact hello@buwryy.net

<p align="center">made with ♡ by <a href="https://github.com/buwryme">buwryme</a></p>
