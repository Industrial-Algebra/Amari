import { expect, it, vi } from 'vitest';
import { fireEvent, render, screen, within } from '../test/test-utils';
import { Holographic } from './Holographic';

it('selects the nearest complete codeword across the phase wrap', async () => {
  render(<Holographic />);
  const card = screen.getByRole('heading', { name: 'Phase Selectors & Nearest Codeword' }).closest<HTMLElement>('.mantine-Card-root')!;
  const run = within(card).getByRole('button', { name: 'Run' });
  const tau = 2 * Math.PI;
  // Fill each 32×32 codeword with its witness phase; perturb word 0 by −0.11.
  const draws = [0.01 / tau, (tau - 0.05) / tau, (tau - 0.02) / tau, 0.5 - 0.11 / 0.5];
  let i = 0;
  const random = vi.spyOn(Math, 'random').mockImplementation(() => draws[Math.min(3, Math.floor(i++ / 1024))]);
  try {
    fireEvent.click(run);
    const output = await within(card).findByText(/Query distances to codewords:/);
    expect(output.textContent?.match(/Codeword \d: [^\n]+/g)).toEqual([
      'Codeword 0: 0.110000', 'Codeword 1: 0.050000 ← selected', 'Codeword 2: 0.080000',
    ]);
  } finally {
    random.mockRestore();
  }
});
