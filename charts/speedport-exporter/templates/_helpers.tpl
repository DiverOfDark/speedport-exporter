{{- define "speedport-exporter.labels" -}}
app.kubernetes.io/name: speedport-exporter
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
helm.sh/chart: {{ .Chart.Name }}-{{ .Chart.Version }}
{{- end }}

{{- define "speedport-exporter.selectorLabels" -}}
app.kubernetes.io/name: speedport-exporter
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}
