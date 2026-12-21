# GitHub and GitLab previews

Previews are created from pull-request (GitHub) and merge-request (GitLab)
webhooks. This page lists what to configure and what the platform does with
each event.

## Endpoints

| Provider | URL | Authentication |
|---|---|---|
| GitHub | `POST /api/webhooks/github` | `x-hub-signature-256` HMAC over the raw body with `GITHUB_WEBHOOK_SECRET` |
| GitLab | `POST /api/webhooks/gitlab` | `X-Gitlab-Token` equal to `GITLAB_WEBHOOK_SECRET` (or `STRATUS_WEBHOOK_SECRET`) |

Both endpoints are public by design (they are outside API auth); the signature
or token is the credential. The body limit is 1 MiB.

GitHub: add a webhook with content type `application/json`, event
**Pull requests**, and the secret from `GITHUB_WEBHOOK_SECRET`.

GitLab: add a webhook for **Merge request events** with the token from
`GITLAB_WEBHOOK_SECRET`.

## Matching a request to an application

The webhook looks for an application whose `repository` equals
`repository.full_name` (GitHub) or `project.path_with_namespace` (GitLab), or
whose slug equals the repository name. Set `repository` on the application when
the slug differs from the repo name.

## Environment

| Variable | Purpose | Default |
|---|---|---|
| `STRATUS_PREVIEW_HOST_SUFFIX` | Suffix for `pr-<n>.<suffix>` hosts | derived from the base domain |
| `STRATUS_PREVIEW_BASE_ENV` | Environment whose resources are replicated | `production` |
| `STRATUS_PREVIEW_IMAGE` | Image to run (usually the built app image) | none |
| `STRATUS_PREVIEW_DATABASE_BRANCH` | Replicate Postgres into a preview database when `true`/`1` | off |
| `STRATUS_PREVIEW_URL_SCHEME` / `STRATUS_PREVIEW_URL_PORT` | `APP_URL` injected into a preview | scheme `https`, no port |
| `STRATUS_PREVIEW_TTL_DAYS` | Delete unused previews after this many days | `7` |
| `STRATUS_GITHUB_TOKEN` | Comment the preview URL on the pull request | unset (no comments) |
| `STRATUS_GITHUB_API` | GitHub API base, for tests or GitHub Enterprise | `https://api.github.com` |

## Events

| Event | Effect |
|---|---|
| `opened`, `reopened`, `ready_for_review` (GitLab `open`/`reopen`) | Create or update the preview; comment the URL when `STRATUS_GITHUB_TOKEN` is set |
| `synchronize` (GitLab `update`) | Update the preview image and edit the existing comment in place |
| `closed`, merged (GitLab `close`/`merge`) | Edit the comment to say the preview was removed, then delete the preview and its resources |

Preview environments scale to zero when idle and are removed by the TTL sweep
even if the webhook is missed.

## Verifying without GitHub

`STRATUS_GITHUB_API` can point at a local HTTP server. The first `opened` event
posts a comment and stores its id on the preview; later pushes edit that
comment (`PATCH /repos/<owner>/<repo>/issues/comments/<id>`), and `closed` edits
it to the removal text. Sign the body with the webhook secret and post it:

```sh
BODY='{"action":"opened","number":7,"repository":{"full_name":"you/app","name":"app"},"pull_request":{"number":7,"head":{"ref":"feature"}}}'
SIG=$(printf '%s' "$BODY" | openssl dgst -sha256 -hmac "$GITHUB_WEBHOOK_SECRET" -hex | sed 's/.*= //')
curl -s -X POST "$APP_URL/api/webhooks/github" \
  -H 'content-type: application/json' \
  -H "x-github-event: pull_request" \
  -H "x-hub-signature-256: sha256=$SIG" \
  -d "$BODY"
```

A successful call returns `preview_created` (or `preview_deleted` for the close
event), and the local sink receives
`POST /repos/<owner>/<repo>/issues/<n>/comments`.
