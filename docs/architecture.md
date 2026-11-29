# Architecture and release gates

Preview 0.1.0 uses a native egui interface to minimize build tooling. PHP and Node can be started from manually installed, trusted binaries in runtime/<module>/<version>. Node arguments must point to a script. PHP FastCGI defaults to localhost. No runtime downloads are performed yet. Database, Nginx and Redis start are deliberately blocked pending safe lifecycle adapters.

Next: per-service configuration templates, graceful shutdown, Windows Job Objects and service supervisor; signed update catalog with pinned SHA-256, safe archive extraction, staging and health checks; database initialization, backups and migration (never swap major versions against existing data); Nginx reverse proxy; launcher and core independent releases; Tauri settings UI if desired. No automatic major upgrades, public bind or default database passwords. Redis on Windows requires a supported distribution or WSL adapter. CI artifact is a preview, not production release.
