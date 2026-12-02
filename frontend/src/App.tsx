import { useEffect, useState } from 'react';
import * as A from './api';

type User = { id: string; email: string; name: string; role: string };

export default function App() {
  const [user, setUser] = useState<User | null>(null);
  const [loading, setLoading] = useState(true);
  const [authMode, setAuthMode] = useState<'login' | 'register'>('login');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [name, setName] = useState('');
  const [err, setErr] = useState('');

  const [projects, setProjects] = useState<any[]>([]);
  const [view, setView] = useState<'projects' | 'project' | 'service' | 'admin'>('projects');
  const [selProject, setSelProject] = useState<any>(null);
  const [services, setServices] = useState<any[]>([]);
  const [selService, setSelService] = useState<any>(null);
  const [deployments, setDeployments] = useState<any[]>([]);
  const [selDep, setSelDep] = useState<any>(null);
  const [envVars, setEnvVars] = useState<any[]>([]);
  const [metrics, setMetrics] = useState<any>(null);
  const [adminOverview, setAdminOverview] = useState<any>(null);

  useEffect(() => {
    (async () => {
      if (A.getToken()) {
        try { const u = await A.Auth.me(); setUser(u); } catch { A.clearToken(); }
      }
      setLoading(false);
    })();
  }, []);

  async function loadProjects() {
    try { setProjects(await A.Projects.list()); } catch (e: any) { setErr(e.message); }
  }
  useEffect(() => { if (user) loadProjects(); }, [user]);

  async function handleAuth(e: any) {
    e.preventDefault();
    setErr('');
    try {
      const r = authMode === 'register'
        ? await A.Auth.register(email, password, name)
        : await A.Auth.login(email, password);
      A.setToken(r.token);
      setUser(r.user);
    } catch (e: any) { setErr(e.message); }
  }

  function logout() { A.clearToken(); setUser(null); setProjects([]); }

  async function openProject(p: any) {
    setSelProject(p);
    try { setServices(await A.Services.list(p.id)); } catch (e: any) { setErr(e.message); }
    setView('project');
  }

  async function openService(s: any) {
    setSelService(s);
    try {
      setEnvVars(await A.EnvVars.list(s.id));
      setDeployments(await A.Deps.list(s.id));
    } catch (e: any) { setErr(e.message); }
    setView('service');
  }

  async function refreshService() {
    if (!selService) return;
    try {
      const s = await A.Services.get(selService.id);
      setSelService(s);
      setEnvVars(await A.EnvVars.list(s.id));
      setDeployments(await A.Deps.list(s.id));
      setMetrics(await A.Metrics.service(s.id));
    } catch (e: any) { setErr(e.message); }
  }

  async function createProject() {
    const n = prompt('Project name');
    if (!n) return;
    try { await A.Projects.create(n); await loadProjects(); } catch (e: any) { setErr(e.message); }
  }

  async function createService() {
    if (!selProject) return;
    const n = prompt('Service name');
    if (!n) return;
    const lang = prompt('Language (rust/node/python/go/static)', 'rust') || 'rust';
    const repo = prompt('Repo URL (or local path, optional)') || '';
    try {
      await A.Services.create(selProject.id, { name: n, language: lang, repo_url: repo });
      setServices(await A.Services.list(selProject.id));
    } catch (e: any) { setErr(e.message); }
  }

  async function handleDeploy() {
    if (!selService) return;
    try {
      await A.Deps.deploy(selService.id);
      setDeployments(await A.Deps.list(selService.id));
    } catch (e: any) { setErr(e.message); }
  }

  async function addEnv() {
    if (!selService) return;
    const k = prompt('Key');
    if (!k) return;
    const v = prompt('Value') || '';
    const secret = confirm('Secret?');
    try {
      await A.EnvVars.create(selService.id, { key: k, value: v, is_secret: secret });
      setEnvVars(await A.EnvVars.list(selService.id));
    } catch (e: any) { setErr(e.message); }
  }

  async function connectGitHub() {
    const token = prompt('GitHub Personal Access Token (repo scope)');
    if (!token) return;
    const username = prompt('GitHub username (optional)') || '';
    try { await A.GitHub.connect(token, username); alert('Connected'); } catch (e: any) { setErr(e.message); }
  }

  if (loading) return <div className="center">Loading...</div>;
  if (!user) {
    return (
      <div className="center">
        <div className="card">
          <h1>AFG Cloud</h1>
          <p className="muted">Deploy Anything. Control Everything.</p>
          <form onSubmit={handleAuth}>
            {authMode === 'register' && <input placeholder="Name" value={name} onChange={e => setName(e.target.value)} />}
            <input placeholder="Email" value={email} onChange={e => setEmail(e.target.value)} />
            <input placeholder="Password" type="password" value={password} onChange={e => setPassword(e.target.value)} />
            <button type="submit">{authMode === 'register' ? 'Register' : 'Login'}</button>
          </form>
          <button className="link" onClick={() => setAuthMode(authMode === 'login' ? 'register' : 'login')}>
            {authMode === 'login' ? 'Create account' : 'Have account? Login'}
          </button>
          {err && <p className="error">{err}</p>}
        </div>
      </div>
    );
  }

  return (
    <div className="layout">
      <aside className="sidebar">
        <div className="brand">AFG Cloud</div>
        <button onClick={() => { setView('projects'); setSelProject(null); setSelService(null); }}>Projects</button>
        {user.role === 'admin' || user.role === 'owner' ? <button onClick={() => { setView('admin'); A.Admin.overview().then(setAdminOverview).catch(e=>setErr(e.message)); }}>Admin</button> : null}
        <button onClick={connectGitHub}>Connect GitHub</button>
        <div className="spacer" />
        <div className="muted small">{user.email} ({user.role})</div>
        <button onClick={logout}>Logout</button>
      </aside>
      <main className="main">
        {err && <div className="errorbar">{err} <button onClick={() => setErr('')}>x</button></div>}
        {view === 'projects' && (
          <div>
            <div className="row"><h2>Projects</h2><button onClick={createProject}>+ New Project</button></div>
            <div className="grid">
              {projects.map(p => (
                <div key={p.id} className="card clickable" onClick={() => openProject(p)}>
                  <h3>{p.name}</h3>
                  <p className="muted">{p.description || 'No description'}</p>
                </div>
              ))}
              {projects.length === 0 && <p className="muted">No projects yet.</p>}
            </div>
          </div>
        )}
        {view === 'project' && selProject && (
          <div>
            <button className="link" onClick={() => { setView('projects'); setSelProject(null); }}>← Back</button>
            <div className="row"><h2>{selProject.name}</h2><button onClick={createService}>+ New Service</button></div>
            <div className="grid">
              {services.map(s => (
                <div key={s.id} className="card clickable" onClick={() => openService(s)}>
                  <h3>{s.name}</h3>
                  <p className="muted">{s.language} · {s.status}</p>
                  {s.repo_url && <p className="muted small">{s.repo_url}</p>}
                </div>
              ))}
              {services.length === 0 && <p className="muted">No services yet.</p>}
            </div>
          </div>
        )}
        {view === 'service' && selService && (
          <div>
            <button className="link" onClick={() => { setView('project'); setSelService(null); }}>← Back</button>
            <div className="row">
              <h2>{selService.name}</h2>
              <span className={`badge ${selService.status}`}>{selService.status}</span>
            </div>
            <div className="card">
              <p><b>Language:</b> {selService.language}</p>
              <p><b>Repo:</b> {selService.repo_url || '—'}</p>
              <p><b>Branch:</b> {selService.branch}</p>
              <p><b>Build:</b> {selService.build_command || 'auto'}</p>
              <p><b>Start:</b> {selService.start_command || 'auto'}</p>
              <p><b>Port:</b> {selService.port || 'auto'}</p>
            </div>
            <div className="row">
              <button onClick={handleDeploy}>Deploy</button>
              <button onClick={() => A.Runtime.start(selService.id).then(refreshService).catch(e=>setErr(e.message))}>Start</button>
              <button onClick={() => A.Runtime.stop(selService.id).then(refreshService).catch(e=>setErr(e.message))}>Stop</button>
              <button onClick={() => A.Runtime.restart(selService.id).then(refreshService).catch(e=>setErr(e.message))}>Restart</button>
              <button onClick={() => A.Runtime.redeploy(selService.id).then(()=>A.Deps.list(selService.id).then(setDeployments)).catch(e=>setErr(e.message))}>Redeploy</button>
              <button onClick={refreshService}>Refresh</button>
            </div>
            <h3>Environment Variables</h3>
            <button onClick={addEnv}>+ Add Variable</button>
            <table className="table">
              <thead><tr><th>Key</th><th>Value</th><th>Secret</th><th></th></tr></thead>
              <tbody>
                {envVars.map(v => (
                  <tr key={v.id}>
                    <td>{v.key}</td>
                    <td>{v.is_secret ? '••••' : (v.value ?? '')}</td>
                    <td>{v.is_secret ? 'yes' : 'no'}</td>
                    <td><button onClick={() => A.EnvVars.delete(selService.id, v.key).then(()=>A.EnvVars.list(selService.id).then(setEnvVars)).catch(e=>setErr(e.message))}>Delete</button></td>
                  </tr>
                ))}
              </tbody>
            </table>
            <h3>Deployments</h3>
            <table className="table">
              <thead><tr><th>ID</th><th>Status</th><th>Port</th><th>PID</th><th>Created</th><th></th></tr></thead>
              <tbody>
                {deployments.map(d => (
                  <tr key={d.id}>
                    <td className="small">{d.id.slice(0,8)}</td>
                    <td><span className={`badge ${d.status}`}>{d.status}</span></td>
                    <td>{d.port || '—'}</td>
                    <td>{d.pid || '—'}</td>
                    <td className="small">{d.created_at}</td>
                    <td><button onClick={() => A.Deployments.logs(d.id).then(l => setSelDep({ id: d.id, ...l })).catch(e=>setErr(e.message))}>Logs</button></td>
                  </tr>
                ))}
              </tbody>
            </table>
            {selDep && (
              <div className="card">
                <h3>Logs — {selDep.id.slice(0,8)}</h3>
                <pre className="log">{selDep.build_log}</pre>
                <h4>Runtime</h4>
                <pre className="log">{selDep.runtime_log}</pre>
              </div>
            )}
            <h3>Metrics</h3>
            <button onClick={() => A.Metrics.service(selService.id).then(setMetrics).catch(e=>setErr(e.message))}>Load Metrics</button>
            {metrics && (
              <div className="card">
                <p>Status: {metrics.status}</p>
                <p>Port: {metrics.port}</p>
                <p>PID: {metrics.pid}</p>
                <p>CPU: {metrics.process.cpu_percent ?? 'N/A'}%</p>
                <p>Memory: {metrics.process.memory_bytes ?? 'N/A'} bytes</p>
                <p>Host memory: {metrics.host.used_memory_bytes} / {metrics.host.total_memory_bytes}</p>
                <p>Host CPUs: {metrics.host.cpu_count}</p>
              </div>
            )}
          </div>
        )}
        {view === 'admin' && (
          <div>
            <h2>Admin Console</h2>
            {adminOverview && (
              <div className="grid">
                <div className="card"><h3>Users</h3><p>{adminOverview.users}</p></div>
                <div className="card"><h3>Projects</h3><p>{adminOverview.projects}</p></div>
                <div className="card"><h3>Services</h3><p>{adminOverview.services}</p></div>
                <div className="card"><h3>Deployments</h3><p>{adminOverview.deployments}</p></div>
                <div className="card"><h3>Running</h3><p>{adminOverview.running_services}</p></div>
              </div>
            )}
            <button onClick={() => A.Admin.overview().then(setAdminOverview).catch(e=>setErr(e.message))}>Refresh</button>
          </div>
        )}
      </main>
    </div>
  );
}
