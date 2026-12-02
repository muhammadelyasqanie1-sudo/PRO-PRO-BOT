const BASE = '/api';

export function getToken() { return localStorage.getItem('token') || ''; }
export function setToken(t: string) { localStorage.setItem('token', t); }
export function clearToken() { localStorage.removeItem('token'); }

export async function api(path: string, opts: RequestInit = {}) {
  const headers: Record<string, string> = { 'Content-Type': 'application/json', ...(opts.headers as any) };
  const t = getToken();
  if (t) headers['Authorization'] = 'Bearer ' + t;
  const res = await fetch(BASE + path, { ...opts, headers });
  if (res.status === 401) { clearToken(); throw new Error('unauthorized'); }
  const text = await res.text();
  let data: any = null;
  try { data = text ? JSON.parse(text) : null; } catch { data = text; }
  if (!res.ok) throw new Error((data && data.error) || data || res.statusText);
  return data;
}

export const Auth = {
  register: (email: string, password: string, name?: string) => api('/auth/register', { method: 'POST', body: JSON.stringify({ email, password, name }) }),
  login: (email: string, password: string) => api('/auth/login', { method: 'POST', body: JSON.stringify({ email, password }) }),
  me: () => api('/auth/me'),
};
export const Projects = {
  list: () => api('/projects'),
  create: (name: string, description?: string) => api('/projects', { method: 'POST', body: JSON.stringify({ name, description }) }),
  get: (id: string) => api('/projects/' + id),
  delete: (id: string) => api('/projects/' + id, { method: 'DELETE' }),
};
export const Services = {
  list: (pid: string) => api('/projects/' + pid + '/services'),
  create: (pid: string, body: any) => api('/projects/' + pid + '/services', { method: 'POST', body: JSON.stringify(body) }),
  get: (id: string) => api('/services/' + id),
  update: (id: string, body: any) => api('/services/' + id, { method: 'PUT', body: JSON.stringify(body) }),
  delete: (id: string) => api('/services/' + id, { method: 'DELETE' }),
};
export const EnvVars = {
  list: (sid: string) => api('/services/' + sid + '/env'),
  create: (sid: string, body: any) => api('/services/' + sid + '/env', { method: 'POST', body: JSON.stringify(body) }),
  update: (sid: string, key: string, body: any) => api('/services/' + sid + '/env/' + encodeURIComponent(key), { method: 'PUT', body: JSON.stringify(body) }),
  delete: (sid: string, key: string) => api('/services/' + sid + '/env/' + encodeURIComponent(key), { method: 'DELETE' }),
};
export const Deps = {
  deploy: (sid: string) => api('/services/' + sid + '/deploy', { method: 'POST', body: JSON.stringify({}) }),
  list: (sid: string) => api('/services/' + sid + '/deployments'),
};
export const Deployments = {
  get: (id: string) => api('/deployments/' + id),
  logs: (id: string) => api('/deployments/' + id + '/logs'),
  cancel: (id: string) => api('/deployments/' + id + '/cancel', { method: 'POST' }),
};
export const Runtime = {
  start: (sid: string) => api('/services/' + sid + '/start', { method: 'POST' }),
  stop: (sid: string) => api('/services/' + sid + '/stop', { method: 'POST' }),
  restart: (sid: string) => api('/services/' + sid + '/restart', { method: 'POST' }),
  redeploy: (sid: string) => api('/services/' + sid + '/redeploy', { method: 'POST' }),
};
export const Metrics = { service: (sid: string) => api('/services/' + sid + '/metrics') };
export const GitHub = {
  connect: (token: string, username?: string) => api('/github/connect', { method: 'POST', body: JSON.stringify({ token, username }) }),
  repos: () => api('/github/repos'),
  disconnect: () => api('/github/disconnect', { method: 'POST' }),
};
export const Admin = { overview: () => api('/admin/overview'), users: () => api('/admin/users') };
