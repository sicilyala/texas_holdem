# RL for Hold-em 

## State

There are $K$ players in one game, the `Dealer (BTN)` is denoted as $1$. 
According to seating sequence, the `Small Blind (SB)` is denoted as $2$, the `Big Blind (BB)` is denoted as $3$, the `Under the Gun (UTG)` is denoted as $4$, until the player denoted as $1$.

Define the basic observation $O_k$ of each player:
- position $k$
- available chips of each round 
- actions of each round 

Therefore, we have $[O_1^T,O_2^T,...,O_K^T]$ as the common observation. 

The State space for each player contains the following variables:
- two Hole Cards
- five Community Cards
- currently total profit
- current Pot
- the common observation

## Action 

The action space includes:
- `Fold`
- `Check`
- `Bet`
- `All-in`

当一个玩家在特定轮次决策时，如果他前面的玩家已经下过注，则他不能选择`Check`，而其余三个动作是合法的。

`Fold`、`Check`(if applicable)、`All-in` are discrete variables with`true` or `false`.
`Bet` is a continuous variable, ranging $(0,1)$. Denote the minimal betting value as `minbet`, the actual betting value is $\lfloor max(\text {minbet},\text {Bet}) \rceil$. 

## Reward 

## Environment

According to [6.3 四轮下注与公共牌](../rule/TEXAS_HOLDEM_RULES.zh-CN.md#63-四轮下注与公共牌), there are at most 4 rounds of bets in one full game. 
One full game is one episode, and one round inside a game is one step. 

| 阶段/Step | 进入阶段时发什么牌 | 公共牌总数 | 本轮起始行动位置 |
|---|---|---:|---|
| 翻牌前 Preflop | 已完成每人两张底牌 | 0 | BB 之后；两人局为 BTN/SB |
| 翻牌 Flop | 烧 1 张，再同时发 3 张公共牌 | 3 | BTN 之后首位有行动资格者 |
| 转牌 Turn | 烧 1 张，再发 1 张公共牌 | 4 | 同上 |
| 河牌 River | 烧 1 张，再发 1 张公共牌 | 5 | 同上 |
| 摊牌 Showdown | 不再发牌 | 5 | 系统自动比较并结算 |

## References

1. **Cepheus.** Michael Bowling, Neil Burch, Michael Johanson, and Oskari Tammelin. (2015). Heads-up limit hold'em poker is solved. *Science, 347*(6218), 145–149. [DOI: 10.1126/science.1259433](https://doi.org/10.1126/science.1259433).

   [Local PDF](../paper-references/2015-bowling-cepheus-science.pdf) · [Author publication record](https://www.johanson.ca/publications/poker/2015-science-hulhe/2015-science-hulhe.html) · [Download source — DocDroid public copy](https://www.docdroid.net/file/download/os3f/limit-poker-is-solved-science-journal-pdf.pdf).

2. **DeepStack.** Matej Moravčík, Martin Schmid, Neil Burch, Viliam Lisý, Dustin Morrill, Nolan Bard, Trevor Davis, Kevin Waugh, Michael Johanson, and Michael Bowling. (2017). DeepStack: Expert-level artificial intelligence in heads-up no-limit poker. *Science, 356*(6337), 508–513. [DOI: 10.1126/science.aam6960](https://doi.org/10.1126/science.aam6960).

   [Local PDF](../paper-references/2017-moravcik-deepstack-science.pdf) · [Download source — University of Vermont](https://cdanfort.w3.uvm.edu/nolink/math/poker-science-2017.pdf).

3. **Libratus.** Noam Brown and Tuomas Sandholm. (2018). Superhuman AI for heads-up no-limit poker: Libratus beats top professionals. *Science, 359*(6374), 418–424. [DOI: 10.1126/science.aao1733](https://doi.org/10.1126/science.aao1733).

   [Local PDF](../paper-references/2018-brown-libratus-science.pdf) · [Download source — author website](https://noambrown.com/papers/17-Science-Superhuman.pdf).

4. **Pluribus.** Noam Brown and Tuomas Sandholm. (2019). Superhuman AI for multiplayer poker. *Science, 365*(6456), 885–890. [DOI: 10.1126/science.aay2400](https://doi.org/10.1126/science.aay2400).

   [Local PDF](../paper-references/2019-brown-pluribus-science.pdf) · [Download source — author website](https://noambrown.com/papers/19-Science-Superhuman.pdf). 

5. **Deep CFR.** Noam Brown, Adam Lerer, Sam Gross, and Tuomas Sandholm. (2019). Deep counterfactual regret minimization. In *Proceedings of the 36th International Conference on Machine Learning*, *Proceedings of Machine Learning Research, 97*, 793–802. PMLR. [Official proceedings](https://proceedings.mlr.press/v97/brown19b.html).

   [Local PDF](../paper-references/2019-brown-deep-cfr-icml.pdf) · [Download source — PMLR](https://proceedings.mlr.press/v97/brown19b/brown19b.pdf). 

6. **ReBeL.** Noam Brown, Anton Bakhtin, Adam Lerer, and Qucheng Gong. (2020). Combining deep reinforcement learning and search for imperfect-information games. In *Advances in Neural Information Processing Systems, 33*, 17057–17069. Curran Associates, Inc. [Official proceedings](https://proceedings.neurips.cc/paper/2020/hash/c61f571dbd2fb949d3fe5ae1608dd48b-Abstract.html).

   [Local PDF](../paper-references/2020-brown-rebel-neurips.pdf) · [Download source — NeurIPS](https://proceedings.neurips.cc/paper_files/paper/2020/file/c61f571dbd2fb949d3fe5ae1608dd48b-Paper.pdf). 

7. **Student of Games.** Martin Schmid, Matej Moravčík, Neil Burch, Rudolf Kadlec, Josh Davidson, Kevin Waugh, Nolan Bard, Finbarr Timbers, Marc Lanctot, G. Zacharias Holland, Elnaz Davoodi, Alden Christianson, and Michael Bowling. (2023). Student of Games: A unified learning algorithm for both perfect and imperfect information games. *Science Advances, 9*(46), eadg3256. [DOI: 10.1126/sciadv.adg3256](https://doi.org/10.1126/sciadv.adg3256).

   [Local PDF](../paper-references/2023-schmid-student-of-games-science-advances.pdf) · [PMC publication record](https://pmc.ncbi.nlm.nih.gov/articles/PMC10651118/) · [Download source — PMC Open Data](https://pmc-oa-opendata.s3.amazonaws.com/PMC10651118.1/PMC10651118.1.pdf). 

8. **PokerBench.** Richard Zhuang, Akshat Gupta, Richard Yang, Aniket Rahane, Zhengyu Li, and Gopala Anumanchipalli. (2025). PokerBench: Training large language models to become professional poker players. *Proceedings of the AAAI Conference on Artificial Intelligence, 39*(24), 26175–26182. [DOI: 10.1609/aaai.v39i24.34814](https://doi.org/10.1609/aaai.v39i24.34814).

   [Local PDF](../paper-references/2025-zhuang-pokerbench-aaai.pdf) · [Download source — AAAI](https://ojs.aaai.org/index.php/AAAI/article/download/34814/36969). 

9. **ToolPoker.** Minhua Lin, Enyan Dai, Hui Liu, Xianfeng Tang, Yuliang Yan, Zhenwei Dai, Jingying Zeng, Zhiwei Zhang, Fali Wang, Hongcheng Gao, Chen Luo, Xiang Zhang, Qi He, and Suhang Wang. (2026). How far are LLMs from professional poker players? Revisiting game-theoretic reasoning with agentic tool use. In *The Fourteenth International Conference on Learning Representations (ICLR 2026)*. [Official proceedings](https://proceedings.iclr.cc/paper_files/paper/2026/hash/03e0712bf85ebe7cec4f1a7fc53216c9-Abstract-Conference.html).

   [Local PDF](../paper-references/2026-lin-toolpoker-iclr.pdf) · [Download source — ICLR](https://proceedings.iclr.cc/paper_files/paper/2026/file/03e0712bf85ebe7cec4f1a7fc53216c9-Paper-Conference.pdf) · [OpenReview record](https://openreview.net/forum?id=vV54ShHvGi). 
