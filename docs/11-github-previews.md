# GitHub and GitLab previews

Previews are created from pull-request (GitHub) and merge-request (GitLab)
webhooks. This page lists what to configure and what the platform does with
each event.

## Automated setup (recommended)

Stratus can create and maintain the GitHub webhook for you. You do not need to
open GitHub repository settings in the normal flow:

1. **Install or upgrade Stratus with Helm.** Leave
   `secrets.githubWebhookSecret` empty and the chart generates a random secret
   and preserves it across upgrades (set an explicit value only if you manage
   webhooks manually or want to know the secret). Set `domain` and
   `ingress.host`, point `*.apps.example.com` (and the console host) at the
   ingress, and enable ACME or a cert-manager issuer for public TLS.
2. **Connect GitHub once per organization** under **Organizations → GitHub**
   (or `stratus github-connect <org> --token <pat>`). Use a PAT with repository
   read access and webhook administration (classic `repo`, or `admin:repo_hook`
   plus repo read). OAuth App installs work too if configured.
3. **Create/update an application** with a GitHub `repository` (`owner/name` or
   a GitHub clone URL) in the dashboard or CLI. Stratus automatically creates or
   updates a webhook on that repository with:
   - URL: `https://<console host>/api/webhooks/github` (derived from `APP_URL`,
     or set `STRATUS_WEBHOOK_URL` explicitly)
   - Content type: `application/json`
   - Events: **Pull requests** and **Pushes**
   - Secret: `GITHUB_WEBHOOK_SECRET` (the chart-managed secret)

   Connecting GitHub also auto-configures webhooks for existing applications in
   that organization. Re-running is idempotent: an existing Stratus webhook
   with the same URL is updated in place, never duplicated.
4. **Verify or repair explicitly** with:

   ```sh
   stratus previews-setup <application>
   # or:
   curl -X POST -H "Authorization: Bearer $STRATUS_TOKEN" \
     -H "Accept: application/json" \
     https://console.apps.example.com/api/applications/<application>/previews/webhook
   ```

   The response includes `id`, `action` (`created` or `updated`), `repository`,
   `url`, and `events`. A `422` means `GITHUB_WEBHOOK_SECRET`, the GitHub
   connection, or the application repository is missing/invalid; a `502`
   usually means the PAT cannot manage webhooks on that repository.
5. **Optional PR comments:** set `secrets.githubToken` to a PAT that can write
   PR comments (classic `repo`/`public_repo`, or fine-grained **Issues** and
   **Pull requests** read/write; the same PAT used for the organization GitHub
   connection usually works) and run `helm upgrade`. GitHub stores pull-request
   conversation comments in its Issues API (`/repos/{owner}/{repo}/issues/{n}/comments`),
   which is why the token needs Issues permission; Stratus only posts for pull
   request numbers from the webhook, never for arbitrary issues. Without the
   token, previews build and work; Stratus just skips comments.

### Manual webhook fallback

If the token cannot manage webhooks, add one in **GitHub → Repository →
Settings → Webhooks → Add webhook** with payload URL
`https://<console host>/api/webhooks/github`, content type
`application/json`, events **Pull requests** and **Pushes**, and the secret
from:

```sh
kubectl -n stratus-system get secret stratus-secrets \
  -o jsonpath='{.data.GITHUB_WEBHOOK_SECRET}' | base64 -d
```

GitLab still uses a manual **Merge request events** webhook with the token from
`GITLAB_WEBHOOK_SECRET` (or `STRATUS_WEBHOOK_SECRET`).

## Endpoints

| Provider | URL | Authentication |
|---|---|---|
| GitHub | `POST /api/webhooks/github` | `x-hub-signature-256` HMAC over the raw body with `GITHUB_WEBHOOK_SECRET` |
| GitLab | `POST /api/webhooks/gitlab` | `X-Gitlab-Token` equal to `GITLAB_WEBHOOK_SECRET` (or `STRATUS_WEBHOOK_SECRET`) |

Both endpoints are public by design (they are outside API auth); the signature
or token is the credential. The body limit is 1 MiB.

GitHub: Stratus registers the webhook automatically (see **Automated setup**
above); use the manual fallback there only if your token cannot manage
webhooks.

GitLab: add a webhook for **Merge request events** with the token from
`GITLAB_WEBHOOK_SECRET`.

## Matching a request to an application

The webhook looks for an application whose `repository` normalizes to
`repository.full_name` (GitHub `owner/name`, including HTTPS/SSH clone URLs) or
equals `project.path_with_namespace` (GitLab), or whose slug equals the
repository name. Set `repository` on the application when the slug differs from
the repo name.

## Environment

| Variable | Purpose | Default |
|---|---|---|
| `STRATUS_PREVIEW_HOST_SUFFIX` | Suffix for `pr-<n>.<suffix>` hosts | derived from the base domain |
| `STRATUS_PREVIEW_BASE_ENV` | Environment whose resources are replicated | `production` |
| `STRATUS_PREVIEW_IMAGE` | Fixed image override; when unset Stratus builds the PR branch natively | none |
| `STRATUS_PREVIEW_ALLOW_FORKS` | Allow native preview builds from fork PRs (inherits base secrets; off by default) | off |
| `STRATUS_GITHUB_DEPLOY_ON_PUSH` | Deploy matching non-preview environments when GitHub pushes to their branch | on |
| `GITHUB_WEBHOOK_SECRET` | HMAC secret for `POST /api/webhooks/github` (chart `secrets.githubWebhookSecret`; auto-generated and preserved by Helm when empty) | generated by Helm |
| `STRATUS_WEBHOOK_URL` | Full public webhook URL override for auto-registration (defaults to `APP_URL` + `/api/webhooks/github`) | derived from `APP_URL` |
| `STRATUS_GITHUB_TOKEN` | Optional token used to post/edit PR preview comments (chart `secrets.githubToken`) | unset |
| `STRATUS_PREVIEW_DATABASE_BRANCH` | Replicate Postgres into a preview database when `true`/`1` | off |
| `STRATUS_PREVIEW_URL_SCHEME` / `STRATUS_PREVIEW_URL_PORT` | `APP_URL` injected into a preview | scheme `https`, no port |
| `STRATUS_PREVIEW_TTL_DAYS` | Delete unused previews after this many days | `7` |
| `STRATUS_GITHUB_API` | GitHub API base, for tests or GitHub Enterprise | `https://api.github.com` |

## Events

| Event | Effect |
|---|---|
| `opened`, `reopened`, `ready_for_review` (GitLab `open`/`reopen`) | Create or update the preview; comment the URL when `STRATUS_GITHUB_TOKEN` is set |
| `synchronize` (GitLab `update`) | Update the preview image and edit the existing comment in place |
| `closed`, merged (GitLab `close`/`merge`) | Edit the comment to say the preview was removed, then delete the preview and its resources |

Preview environments scale to zero when idle and are removed by the TTL sweep
even if the webhook is missed.

## Native preview builds

On a supported provider webhook Stratus now builds the pull-request branch
itself unless `STRATUS_PREVIEW_IMAGE` pins an existing image:

- `opened`, `reopened`, `ready_for_review`, and `synchronize` create/update the
  Preview CR and enqueue a normal `Deployment` (triggered_by `preview`) for the
  pull-request environment. The build uses the application's configured runtime,
  repository, branch/commit, build commands, root directory, and registry
  exactly like a production deploy, then runs the deploy command and readiness
  checks before marking the preview `ready` with the built image. Build status
  and live logs are available on the preview's deployment
  (`/api/deployments/{id}/logs` / dashboard build logs).
- A newer push cancels the previous in-flight preview deployment/build and
  starts a new one; the previous image keeps serving until the new rollout is
  live.
- `closed` deletes the preview, its derived environment, database branch, and
  in-flight build; a merge push to the branch triggers the matching production
  environment deploy (`STRATUS_GITHUB_DEPLOY_ON_PUSH`, default on).
- Fork pull requests are ignored by default because building untrusted code
  would inherit the base environment's secrets. Set
  `STRATUS_PREVIEW_ALLOW_FORKS=true` to build from the fork's clone URL when
  that is acceptable for the install.

Each GitHub repository needs a webhook pointing at
`https://<console host>/api/webhooks/github` (content type `application/json`,
events **Pull requests** and **Pushes**, secret from `GITHUB_WEBHOOK_SECRET`).
With the automated setup above, Stratus creates/updates it through the GitHub
API; the manual fallback is also documented above. The Helm chart exposes
`secrets.githubWebhookSecret` (auto-generated if empty) and optional
`secrets.githubToken` (for PR comments; requires Issues/Pull requests write).
Applications are matched by normalized `repository` (`owner/name`, including
GitHub clone URLs) or slug. In the dashboard, previews display their build
status, commit, image, failure reason, and a link to build logs.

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
