# GreenTests for VS Code (frozen)

This extension is **frozen** while the project focuses on the CLI and CI
workflow for Python and TypeScript. It talks to the GreenTests REST server,
which is also frozen and currently not part of the default build.

Known issues before it is resumed:

- Test generation never completes: the server routes with path parameters
  (`/api/generate-tests/{job_id}`) return 404.
- The `greentestsStatus` view is declared but has no provider.
- `greentests.autoIndex` triggers a full re-index on every save.

See the project roadmap before contributing here.
