{{- define "stratus.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "stratus.fullname" -}}
{{- if .Values.nameOverride -}}
{{- .Values.nameOverride | trunc 40 | trimSuffix "-" -}}
{{- else if eq .Release.Name "stratus" -}}
stratus
{{- else -}}
{{- .Release.Name | trunc 40 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}

{{- define "stratus.namespace" -}}
{{- default .Release.Namespace .Values.namespace -}}
{{- end -}}

{{- define "stratus.labels" -}}
app.kubernetes.io/name: {{ include "stratus.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{- define "stratus.selectorLabels" -}}
app.kubernetes.io/name: {{ include "stratus.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{- define "stratus.image" -}}
{{- $repository := required "image.repository is required" .repository -}}
{{- $digest := default "" .digest -}}
{{- if $digest -}}
{{- if not (regexMatch "^sha256:[a-fA-F0-9]{64}$" $digest) -}}
{{- fail (printf "image.digest must be sha256:<64 hex characters>, got %q" $digest) -}}
{{- end -}}
{{- printf "%s@%s" $repository $digest -}}
{{- else -}}
{{- printf "%s:%s" $repository (required "image.tag is required when digest is not set" .tag) -}}
{{- end -}}
{{- end -}}

{{- define "stratus.acmeIssuer" -}}
{{- if .Values.gateway.tls.acme.name -}}
{{- .Values.gateway.tls.acme.name -}}
{{- else -}}
{{- printf "%s-acme" (include "stratus.fullname" .) -}}
{{- end -}}
{{- end -}}
