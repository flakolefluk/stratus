# Stratus deploy action

Trigger a deployment from a workflow:

```yaml
- uses: ./.github/actions/stratus-deploy
  with:
    base-url: https://stratus.example.com
    token: ${{ secrets.STRATUS_TOKEN }}
    environment: staging
    image: registry.example.com/acme/app:${{ github.sha }}
    commit: ${{ github.sha }}
```

Omit `image` to build from the environment's repository. The action prints the
deployment JSON and exports `deployment` (`id status`).
