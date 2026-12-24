# Security

Docnux deletes files and has a helper that runs as administrator, so security reports get priority. The same goes for DocMac, which runs a part of itself as administrator when you uninstall some apps.

**Report privately** through [Report a vulnerability](https://github.com/falaaaaaaafel/docnux/security/advisories/new). If that page is not available to you, open an issue that says only that you found a security problem, without details, and you will be given a private way to send them.

Please include the version, your distribution or version of macOS, and the steps to reproduce it.

**What matters most**

- Making the helper, or the administrator part of DocMac, delete, run or change anything outside its fixed lists
- Getting a protected or mounted folder deleted
- DocMac: getting anything deleted that belongs in Quarantine, or touching a file in the cloud
- Reading another user's quarantined files

Fixes go into the latest release. Older versions are not updated.

[How Docnux works](docs/how-it-works.md) describes the helper and the checks.
