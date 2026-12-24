#!/usr/bin/env bash
# Install the packaged crate (exactly what `cargo package` ships) into a fresh
# laravel/rust skeleton app, with a migration, routes and a test from this folder.
# Usage: ci/consumer/setup.sh <unpacked-crate-dir> <app-dir> [extra laravel-rust feature]
set -euo pipefail
crate_dir=$(cd "$1" && pwd)
app_dir=$2
extra_feature=${3:-}
here=$(cd "$(dirname "$0")" && pwd)

git clone --depth 1 --branch 0.x https://github.com/laravel/rust "$app_dir"
cd "$app_dir"

cat >> Cargo.toml <<TOML

[dependencies.laravel-cascade-soft-deletes]
path = "$crate_dir"
TOML

if [ -n "$extra_feature" ]; then
  python3 - "$extra_feature" <<'PY'
import pathlib, sys
p = pathlib.Path("Cargo.toml"); s = p.read_text()
s = s.replace('features = ["database-postgres"', f'features = ["{sys.argv[1]}", "database-postgres"', 1)
p.write_text(s)
PY
fi

cp "$here/migration.rs" database/migrations/2026_12_24_000000_create_blog_tables.rs
cp "$here/blog.rs" src/routes/blog.rs
cp "$here/blog_test.rs" tests/blog.rs

python3 - <<'PY'
import pathlib
mod = pathlib.Path("src/routes/mod.rs")
mod.write_text(mod.read_text() + "\npub mod blog;\n")
api = pathlib.Path("src/routes/api.rs")
s = api.read_text()
s = s.replace("pub fn routes(route: &mut Router) {", "pub fn routes(route: &mut Router) {\n    crate::routes::blog::routes(route);", 1)
api.write_text(s)
app = pathlib.Path("src/app.rs")
s = app.read_text()
s = s.replace("Application::configure()", "Application::configure()\n        .with_providers(|providers| {\n            providers.add(laravel_cascade_soft_deletes::CascadeServiceProvider::new(crate::routes::blog::graph()));\n        })", 1)
app.write_text(s)
PY
grep -n "blog\|cascade" src/app.rs src/routes/api.rs src/routes/mod.rs Cargo.toml
