# Kubernetes lab: NISAR Pro on a local cluster (you run every command)

Goal: board #11 "Real Kubernetes test". At the end you can say, and show, that NISAR Pro's Helm chart
runs on a real Kubernetes cluster in both modes (one pod, and queue + KEDA workers), survives a pod
kill, and upgrades and rolls back. Everything here runs on your PC (rootless podman + kind), costs nothing.

Rules for yourself:
- Run one step, read the output, write one line in your notes (`~/k8s_notes.md`): what you ran, what you saw,
  what surprised you. Those notes become your interview story and the LinkedIn post.
- If a step fails, do not jump ahead. Paste the error to Claude, or better, read it first and guess.
- Nothing here needs `sudo` (the cgroup delegation file is already done).

Machine facts this guide assumes (checked 2026-12-08): 4 cores, 15 GB RAM, cgroup v2 with
`cpu cpuset io memory pids` delegated to your user, podman rootless, image
`ghcr.io/adityanarayannayak-2/nisar-pro:main` public. The chart's defaults (2 CPU / 3 Gi per pod, 100 Gi disk)
are for real servers, so every install below shrinks them.

---

## Part 0. Given in chat on 2026-12-08 (do these first if not done)

- Step 1/2: cgroup delegation check and the "GNOME terminal cgroup has only memory pids" trap.
- Step 3: kind v0.27.0 and helm v3.17.3 into `~/.local/bin` after `sha256sum -c`. Check: `kind version; helm version --short`.

## Part 1. Create the cluster

### 1.1 Create it inside a delegated scope

```bash
systemd-run --user --scope -q -p Delegate=yes \
  env KIND_EXPERIMENTAL_PROVIDER=podman kind create cluster --name nisar --wait 180s
```

- `systemd-run --user --scope -p Delegate=yes`: start the command in a new cgroup that owns its controllers
  (fixes the trap from step 2). `-q` = quiet.
- `KIND_EXPERIMENTAL_PROVIDER=podman`: kind uses docker by default; this tells it to use podman.
- `--wait 180s`: wait until the control plane is Ready.
- Expect: "Creating cluster "nisar" ...", ticks for each stage, then "Set kubectl context to kind-nisar".
- Interview: "kind runs a whole Kubernetes node as one container. Same API as EKS/GKE, so the chart I test here
  is the chart I deploy there."

Every later `kind` command needs the same `KIND_EXPERIMENTAL_PROVIDER=podman` (kubectl and helm do not).
Make it permanent for this terminal: `export KIND_EXPERIMENTAL_PROVIDER=podman`.

### 1.2 Look at what you made

```bash
kubectl config current-context
kubectl get nodes -o wide
kubectl get pods -A
kubectl get storageclass
podman ps
```

- Expect: context `kind-nisar`; one node `nisar-control-plane` Ready; system pods (coredns, etcd,
  kube-apiserver, kube-scheduler, kube-proxy, kindnet, local-path-provisioner) Running; StorageClass `standard
  (default)` from `rancher.io/local-path`; one podman container `nisar-control-plane`.
- Interview: be able to say in one line what each system pod does. etcd = the database of the cluster state,
  apiserver = the only door to it, scheduler = picks a node for each pod, controller-manager = loops that make
  reality match the spec, kubelet = runs pods on the node, kube-proxy = Service networking, coredns = DNS
  names for Services, local-path = makes a folder on the node for each volume claim.

### 1.3 Old leftovers (optional cleanup, from ~2 weeks ago)

```bash
kubectl config get-contexts
podman ps -a --filter name=k3s-nisar
```

If you do not need them: `kubectl config delete-context kind-sar-cluster` and `podman rm k3s-nisar`.
Look first, delete second: that is the habit.

## Part 2. Mode A: one pod (the default chart)

### 2.1 Read the chart before installing it

```bash
cd ~/Desktop/sar_analyzer
helm lint deploy/helm/nisar-pro
helm template nisar-pro deploy/helm/nisar-pro \
  --set image.tag=main \
  --set resources.requests.cpu=1 --set resources.requests.memory=1Gi --set resources.limits.memory=3Gi \
  --set persistence.size=10Gi | less
```

- `helm template` renders the YAML without touching the cluster. Find in it: the Deployment (strategy
  Recreate, why?), the PVC, the Service, the three probes, the securityContext (non-root 10001, read-only root
  filesystem, all capabilities dropped).
- Why `image.tag=main`: the chart's appVersion is 1.0.0, but the registry only has `main` and `latest`.
  (A real fix for later: publish version tags from CI so appVersion and tag match.)
- Why Recreate: the data volume is ReadWriteOnce, so the old pod must stop before the new one can mount it.

### 2.2 Install

```bash
kubectl create namespace nisar
helm install nisar-pro deploy/helm/nisar-pro -n nisar \
  --set image.tag=main \
  --set resources.requests.cpu=1 --set resources.requests.memory=1Gi --set resources.limits.memory=3Gi \
  --set persistence.size=10Gi
kubectl -n nisar get pods -w
```

- Expect: the pod goes Pending -> ContainerCreating (pulling the image, takes minutes the first time) ->
  Running, READY 1/1 after the startup probe passes. Ctrl+C stops the watch.
- If it stays Pending: `kubectl -n nisar describe pod <name>` and read Events at the bottom (usually CPU/memory
  requests too big, or the PVC not bound).

### 2.3 Open it

```bash
kubectl -n nisar port-forward svc/nisar-pro 3000:80
```

Open http://localhost:3000/app in the browser. Second terminal:
`curl -s localhost:3000/healthz; curl -s localhost:3000/readyz; curl -s localhost:3000/metrics | head`.
(Stop your normal gateway first if it already uses port 3000, or forward to 3001:80.)

### 2.4 Give it data and run a real flood pair

The Sentinel-1 Assam pair (17 and 29 Jul 2026, 1.8 GB each) is small enough:

```bash
POD=$(kubectl -n nisar get pod -l app.kubernetes.io/instance=nisar-pro -o name | cut -d/ -f2)
for f in ~/Desktop/sar_analyzer/sar-gateway/data/S1D_IW_GRDH_1SDV_202607{17,29}*_VV.tif; do
  kubectl -n nisar cp "$f" "$POD:/var/lib/nisar-pro/data/"; done
kubectl -n nisar exec "$POD" -- ls -la /var/lib/nisar-pro/data/
```

Then start the run from the dashboard (Processing tab, pick the two files, full scene) and watch
`kubectl -n nisar logs -f "$POD"` and `kubectl top pod -n nisar` (needs metrics-server; kind has none, so
skip `top` or read memory from the dashboard / `/metrics`).
Write down: run time and flood extent. On your PC the same pair, full scene, gave flood extent
401.86 km² (99,301 acres), run-45b7940a (`results/jobs/run-45b7940a/run-45b7940a_flood.json`, `total_flood_km2`).
Use the same settings as that run (look at its `job.json` `request`), and the cluster run must give the same
number. Same input + same engine = same output: that is the test. (The `main` image may be older than your
local engine; if the number differs, check the image's version first, that is a real finding too.)

### 2.5 Kill the pod (self-healing)

```bash
kubectl -n nisar delete pod "$POD"
kubectl -n nisar get pods -w
```

- Expect: a new pod with a new name, Running again, and your finished run still in the dashboard (it lives on
  the PVC, not in the pod).
- Interview: "Deployment keeps 1 replica; the PVC keeps the data; pods are cattle."

## Part 3. Upgrade and roll back

```bash
helm -n nisar upgrade nisar-pro deploy/helm/nisar-pro --reuse-values --set logLevel=debug
helm -n nisar history nisar-pro
kubectl -n nisar get deploy nisar-pro -o jsonpath='{.spec.template.spec.containers[0].env}'; echo
helm -n nisar rollback nisar-pro 1
helm -n nisar history nisar-pro
```

- Expect: revision 2 with RUST_LOG=debug, then revision 3 which is a copy of revision 1 (rollback makes a new
  revision, it does not delete history).
- Interview: "Helm stores every release as a Secret in the namespace (`kubectl -n nisar get secrets`), that is
  how rollback knows the old values."

## Part 4. Mode B: queue + KEDA workers

### 4.1 Install KEDA (the autoscaler)

```bash
helm repo add kedacore https://kedacore.github.io/charts
helm repo update
helm search repo kedacore/keda
```

Write down the CHART VERSION it shows, then pin it (replace X.Y.Z):

```bash
helm install keda kedacore/keda -n keda --create-namespace --version X.Y.Z
kubectl -n keda get pods -w
kubectl get crd | grep keda
```

- Interview: "KEDA adds CRDs like ScaledJob and reads external queues (Redis here) to scale to zero."

### 4.2 Switch NISAR Pro to queue mode

```bash
helm -n nisar upgrade nisar-pro deploy/helm/nisar-pro --reuse-values \
  --set queue.enabled=true --set worker.mode=keda --set worker.maxReplicas=1 \
  --set worker.resources.requests.cpu=1 --set worker.resources.requests.memory=1Gi \
  --set worker.resources.limits.memory=3Gi
kubectl -n nisar get pods,scaledjob,jobs
```

- Expect: a Redis pod, the gateway pod, a ScaledJob, and NO worker pod (zero when idle).
- `maxReplicas=1` because 4 cores cannot run two engine runs well.
- One node, so the ReadWriteOnce volume is shared by gateway and workers without problems. On a real cluster
  with many nodes it must be ReadWriteMany (EFS/Filestore/Azure Files). Know why.

### 4.3 Watch it scale from zero

Terminal 1: `kubectl -n nisar get pods -w`. Terminal 2: start the same pair again from the dashboard with
"run again" (force), or another pair. Expect: a `nisar-pro-worker-...` pod appears within ~10 s
(pollingInterval), runs, Completes, and nothing is left running afterwards.

```bash
kubectl -n nisar exec nisar-pro-redis-0 -- redis-cli LLEN nisar:queue   # Redis is a StatefulSet: pod name ends in -0
kubectl -n nisar logs job/<worker job name>
```

### 4.4 Kill a worker mid-run

Start a run, then while the worker pod runs: `kubectl -n nisar delete pod <worker pod>`.
Expect (from the code: SIGTERM -> worker stops the engine and puts the run back in the queue; the reaper
requeues lease-less runs twice, then fails them): a new worker Job picks the same run up again. Write down
exactly what you saw, including if it did NOT behave like this. That is a real finding.

## Part 5. Clean up

```bash
helm -n nisar uninstall nisar-pro
helm -n keda uninstall keda
KIND_EXPERIMENTAL_PROVIDER=podman kind delete cluster --name nisar
podman ps -a
```

## Part 6. Turn it into proof (do not skip)

1. Your notes -> `Docs/devops/k8s_lab_results.md`: date, versions (kind, helm, KEDA chart, k8s node), every
   number you measured (pull time, run time, extent), every problem and its fix. Only things you saw.
2. One screenshot: `kubectl get pods -w` while the worker scales 0 -> 1 -> 0.
3. CV line (only after it is done): "Ran the product's Helm chart on Kubernetes (kind, rootless podman): one-pod
   and Redis queue + KEDA ScaledJob modes, scale-to-zero, pod-kill recovery, Helm upgrade/rollback."
4. Then board #12: the same chart on one real cloud cluster (GKE Autopilot or EKS) with the Terraform in
   `deploy/terraform/`. Delete it the same day; set a billing alert first.

## Questions you should be able to answer after this lab

- Pod vs Deployment vs Job vs ScaledJob. Why are workers Jobs and not a Deployment here?
- requests vs limits. What happens when a pod passes its memory limit? (OOMKilled.) Its CPU limit? (throttled)
- Why does the chart set no CPU limit?
- startup vs liveness vs readiness probe. What does each do when it fails?
- ReadWriteOnce vs ReadWriteMany. Why does queue mode need RWX on a multi-node cluster?
- What does Helm store, and where? How does rollback work?
- Why rootless containers, read-only root filesystem, drop ALL capabilities?
- How would you make the image tag match the chart version? (CI tags on release, `appVersion` bump.)
