import { describe, expect, it } from 'vitest';
import { compareVersions, modelRelease, modelReleases, namedModel } from './modelSeries';

describe('modelRelease', () => {
  it.each([
    ['Claude Opus 4.5 Released', 'claude opus', [4, 5], 'claude opus 4.5'],
    ['Anthropic Releases Claude 3.5 Sonnet', 'claude sonnet', [3, 5], 'claude sonnet 3.5'],
    ['GPT-4o Update Rolls Out in ChatGPT', 'gpt', [4], 'gpt 4o'],
    ['GPT 4o-mini Updated', 'gpt mini', [4], 'gpt 4o mini'],
    ['GPT-4.1 mini Replaces GPT-4o mini', 'gpt mini', [4, 1], 'gpt 4.1 mini'],
    ['GPT‑5.3‑Codex Released', 'gpt codex', [5, 3], 'gpt 5.3 codex'],
    ['GPT-5-Codex-Max Released', 'gpt codex max', [5], 'gpt 5 codex max'],
    ['GPT-5.2 Thinking Gets Thinking-Time Settings', 'gpt', [5, 2], 'gpt 5.2 thinking'],
    ['GPT-5.6 Sol Rolls Out in ChatGPT', 'gpt', [5, 6], 'gpt 5.6 sol'],
    ['GPT-5.3 Instant Update', 'gpt instant', [5, 3], 'gpt 5.3 instant'],
    ['OpenAI o3-pro Released', 'o pro', [3], 'o 3 pro'],
    ['OpenAI o3 and o4-mini Released', 'o', [3], 'o 3'],
    ['OpenAI Releases gpt-oss-120b and gpt-oss-20b', 'gpt-oss', [0], 'gpt-oss 0'],
    ['Gemini 2.5 Pro Released', 'gemini pro', [2, 5], 'gemini 2.5 pro'],
    ['Gemini 3.8 Live and 3.8 Live Extended Thinking released', 'gemini live', [3, 8], 'gemini 3.8 live'],
    ['Qwen3.8-Max Released', 'qwen', [3, 8], 'qwen 3.8'],
    ['GLM-4.5V Released', 'glm', [4, 5], 'glm 4.5'],
    ['GLM-5V-Turbo Released', 'glm', [5], 'glm 5'],
    ['Kimi K2-0905 Released', 'kimi', [2], 'kimi 2'],
    ['MiniMax-M2.5 Released', 'minimax', [2, 5], 'minimax 2.5'],
    ['Mistral Small 3.2 Released', 'mistral small', [3, 2], 'mistral small 3.2'],
    ['Gemma 3 4B, 12B, 27B and 1B Released', 'gemma', [3], 'gemma 3'],
    ['MiMo-V2.6-Pro and MiMo-V2.6-Flash Released', 'mimo', [2, 6], 'mimo 2.6'],
    ['Muse Spark Released', 'muse spark', [0], 'muse spark 0'],
    ['Muse Spark 1.3 Released', 'muse spark', [1, 3], 'muse spark 1.3'],
    ['Granite 4.2 8B, 3B and 30B Released', 'granite', [4, 2], 'granite 4.2'],
    ['Claude Fable 5 and Claude Mythos 5 Released', 'claude fable', [5], 'claude fable 5'],
    ['Phi-4 Released', 'phi', [4], 'phi 4'],
    ['Command R Plus and Command R (August 2024) Released', 'command', [1], 'command 1'],
    ['Command A Released', 'command', [2], 'command 2'],
    ['Step 3.5 Flash Released', 'step', [3, 5], 'step 3.5'],
    ['Ministral 8B and Ministral 3B Released', 'ministral', [0], 'ministral 0'],
    ['Trinity-Large-Thinking Released', 'trinity large', [0], 'trinity large 0'],
    ['Solar Pro 4 Released', 'solar pro', [4], 'solar pro 4'],
    ['GPT-Image-2.5 Flare and Sunburst Released', 'gpt-image', [2, 5], 'gpt-image 2.5'],
    ['Lyria 3.5 Comes to the Gemini App', 'lyria', [3, 5], 'lyria 3.5'],
    ['Qwen3-235B-A22B-Thinking-2507 Released', 'qwen', [3], 'qwen 3'],
    ['Qwen-Plus (Qwen2.5-Plus, qwen-plus-2025-01-25) Released', 'qwen', [2, 5], 'qwen 2.5'],
  ])('%s', (title, line, version, model) => {
    expect(modelRelease(title)).toEqual({ line, version, model });
  });

  it('threads nothing that names no known model line', () => {
    expect(modelRelease('Anthropic Expected to Release Its Next Claude Opus Model')).toBeUndefined();
    expect(modelRelease('OpenAI pauses new $200 ChatGPT Pro sign-ups')).toBeUndefined();
    expect(modelRelease('Updates to the OpenAI Model Spec')).toBeUndefined();
    expect(modelRelease('Photo op on 3rd Street')).toBeUndefined();
  });
});

describe('modelReleases', () => {
  it('names every model in the title, first first', () => {
    expect(modelReleases('OpenAI o3 and o4-mini Released').map((r) => r.model)).toEqual(['o 3', 'o 4 mini']);
    expect(modelReleases('GPT-4.1 mini Replaces GPT-4o mini in ChatGPT').map((r) => r.model)).toEqual(['gpt 4.1 mini', 'gpt 4o mini']);
    expect(modelReleases('Claude Opus 4.5 Released')).toHaveLength(1);
  });
});

describe('compareVersions', () => {
  it('compares part by part', () => {
    expect(compareVersions([4, 5], [4, 6])).toBeLessThan(0);
    expect(compareVersions([5], [4, 8])).toBeGreaterThan(0);
    expect(compareVersions([4], [4, 0])).toBe(0);
  });
});

describe('namedModel', () => {
  it('reads a lab brand plus one name word from a product name', () => {
    expect(namedModel('Gemini Titanium')).toEqual({ line: 'gemini titanium', version: [0], model: 'gemini titanium 0' });
    expect(namedModel('Gemini Enterprise')).toBeUndefined();
    expect(namedModel('Claude Code')).toBeUndefined();
    expect(namedModel('Tesla Model Y')).toBeUndefined();
    expect(namedModel(null)).toBeUndefined();
  });
});
