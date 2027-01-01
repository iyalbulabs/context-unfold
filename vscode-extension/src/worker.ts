import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import { createInterface } from 'node:readline';

export class WorkerClient {
  private process: ChildProcessWithoutNullStreams;
  private sequence = 0;
  private pending = new Map<number, { resolve: (data: any) => void; reject: (error: Error) => void; timer: NodeJS.Timeout }>();

  constructor(binary: string) {
    this.process = spawn(binary, ['worker'], { windowsHide: true });
    const lines = createInterface({ input: this.process.stdout });
    lines.on('line', line => {
      try {
        const response = JSON.parse(line);
        const request = this.pending.get(response.id);
        if (!request) return;
        this.pending.delete(response.id);
        clearTimeout(request.timer);
        if (response.error) request.reject(new Error(response.error));
        else request.resolve(response.data);
      } catch {
        this.fail(new Error('Invalid worker response'));
      }
    });
    // Drain diagnostics without copying possibly sensitive data to logs.
    this.process.stderr.resume();
    this.process.on('error', error => this.fail(error));
    this.process.on('exit', () => this.fail(new Error('Context worker stopped')));
    this.process.stdin.on('error', error => this.fail(error));
  }

  private fail(error: Error) {
    for (const request of this.pending.values()) {
      clearTimeout(request.timer);
      request.reject(error);
    }
    this.pending.clear();
  }

  request(data: Record<string, unknown>): Promise<any> {
    return new Promise((resolve, reject) => {
      const id = ++this.sequence;
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error('Evidence request timed out'));
      }, 120000);
      this.pending.set(id, { resolve, reject, timer });
      this.process.stdin.write(JSON.stringify({ id, ...data }) + '\n');
    });
  }

  dispose() {
    this.fail(new Error('Context worker closed'));
    this.process.kill();
  }
}
