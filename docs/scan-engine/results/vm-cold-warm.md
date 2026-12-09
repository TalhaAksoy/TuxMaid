| state | fs | backend | runs | median ms | min | max | read MiB | user ms | sys ms | RSS MiB | bytes |
|---|---|---|---|---|---|---|---|---|---|---|---|
| COLD | btrfs | treemap-legacy | 5 | 692.1 | 682.4 | 763.5 | 92.6 | 64 | 542 | 9.2 | [895123456] |
| COLD | btrfs | treemap-parallel | 5 | 259.5 | 255.1 | 276.0 | 92.6 | 52 | 657 | 4.1 | [895123456] |
| COLD | ext4 | treemap-legacy | 5 | 790.9 | 781.3 | 1086.2 | 190.1 | 85 | 535 | 9.3 | [895123456] |
| COLD | ext4 | treemap-parallel | 5 | 273.6 | 259.6 | 306.8 | 190.1 | 58 | 600 | 4.0 | [895123456] |
| COLD | xfs | treemap-legacy | 5 | 527.3 | 520.9 | 656.8 | 115.6 | 72 | 402 | 9.2 | [895123456] |
| COLD | xfs | treemap-parallel | 5 | 179.3 | 177.8 | 185.7 | 115.6 | 53 | 451 | 4.0 | [895123456] |
| WARM | btrfs | treemap-legacy | 5 | 231.2 | 225.5 | 238.4 | 0.0 | 52 | 176 | 9.4 | [895123456] |
| WARM | btrfs | treemap-parallel | 5 | 59.7 | 56.1 | 67.3 | 0.0 | 47 | 184 | 3.9 | [895123456] |
| WARM | ext4 | treemap-legacy | 5 | 241.1 | 231.6 | 264.2 | 0.0 | 48 | 194 | 9.4 | [895123456] |
| WARM | ext4 | treemap-parallel | 5 | 58.2 | 55.7 | 62.4 | 0.0 | 38 | 185 | 3.9 | [895123456] |
| WARM | xfs | treemap-legacy | 5 | 195.2 | 189.9 | 196.0 | 0.0 | 52 | 143 | 9.4 | [895123456] |
| WARM | xfs | treemap-parallel | 5 | 44.6 | 42.6 | 52.1 | 0.0 | 36 | 136 | 3.8 | [895123456] |
