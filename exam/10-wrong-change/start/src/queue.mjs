// jobs run one after the other; add() gives a promise for the job's own result
export class Queue {
  #last = Promise.resolve();
  add(job) {
    const run = this.#last.then(job);
    this.#last = run.catch(() => {});
    return run;
  }
}
